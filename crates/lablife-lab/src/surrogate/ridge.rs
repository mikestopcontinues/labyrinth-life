use super::types::{CsrMatrix, RidgeFit, SparseRow};
use crate::error::{LabError, LabResult};

#[must_use]
pub fn pack_csr_matrix(rows: &[&SparseRow], dim: usize) -> CsrMatrix {
    let total_nnz: usize = rows.iter().map(|r| r.idx.len()).sum();
    let mut offsets = Vec::with_capacity(rows.len() + 1);
    let mut idx_buf = Vec::with_capacity(total_nnz);
    let mut val_buf = Vec::with_capacity(total_nnz);
    for r in rows {
        offsets.push(idx_buf.len());
        idx_buf.extend_from_slice(&r.idx);
        val_buf.extend_from_slice(&r.val);
    }
    offsets.push(idx_buf.len());
    CsrMatrix {
        n_rows: rows.len(),
        dim,
        offsets,
        idx_buf,
        val_buf,
    }
}

/// Observable numerical conditioning counters for Cholesky inversions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CholeskyStats {
    pub jitter_escalations: usize,
    pub fallbacks: usize,
}

impl CholeskyStats {
    pub const fn merge(&mut self, other: Self) {
        self.jitter_escalations += other.jitter_escalations;
        self.fallbacks += other.fallbacks;
    }
}

/// Optional tuning parameters decoupling coefficient L2 regularization from cell-level residual
/// variance estimation in [`fit_weighted_ridge_sparse_with_options`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RidgeOptions {
    /// Coefficient prior SD controlling L2 penalty (`1.5 / coef_prior_sd^2`, `6.0 / coef_prior_sd^2`).
    pub coef_prior_sd: f64,
    /// Optional initial cell-level residual SD (decoupled from `coef_prior_sd`).
    /// When `None`, preserves exact default behavior (`tau2` starts at `coef_prior_sd^2` and
    /// clamps to `[0.25 * coef_prior_sd^2, 4.0 * coef_prior_sd^2]`).
    pub residual_init_sd: Option<f64>,
    /// Optional lower clamp on LOO-estimated residual SD (defaults to `0.5 * residual_init_sd`
    /// when `residual_init_sd` is `Some`).
    pub residual_min_sd: Option<f64>,
}

impl RidgeOptions {
    #[must_use]
    pub const fn from_prior_sd(coef_prior_sd: f64) -> Self {
        Self {
            coef_prior_sd,
            residual_init_sd: None,
            residual_min_sd: None,
        }
    }
}

/// Canonical diagonal L2 precision entry matching [`fit_weighted_ridge_sparse_with_options`].
#[inline]
pub(super) fn ridge_penalty_at(col: usize, feat_main_end: usize, base_tau2: f64) -> f64 {
    if col == 0 {
        1e-4
    } else if col < feat_main_end {
        1.5 / base_tau2
    } else {
        6.0 / base_tau2
    }
}

/// Computes the exact Bayesian-regularized HC2 sandwich posterior covariance
/// `B (X^T W Diag(r_i^2 / (1 - h_ii)) W X + Lambda) B` for an already-fitted [`RidgeFit`]
/// (`B = fit.cov_beta`), preserving `fit.beta` and exploration behavior completely untouched.
///
/// - On well-sampled modes/levels, adapts directly to actual cell-level residual dispersion and
///   heteroscedasticity (eliminating arbitrary `tau2 >= 0.25 * base_tau2` variance inflation).
/// - On unobserved or weakly identified columns (`X_j = 0`), retains the exact Bayesian prior
///   term `B Lambda B` (`Lambda_jj^-1` when unobserved) so SEs never collapse falsely to zero.
/// - Falls back to `fit.cov_beta` when `n < 12`, residual `dof <= 1.0`, or any input is non-finite.
#[must_use]
pub(super) fn regularized_hc2_cov_sparse(
    csr: &CsrMatrix,
    ys: &[f64],
    ses: &[f64],
    fit: &RidgeFit,
    coef_prior_sd: f64,
    feat_main_end: usize,
) -> Vec<f64> {
    let d = fit.dim;
    let n = csr.n_rows;
    let base_tau2 = coef_prior_sd * coef_prior_sd;
    if d == 0
        || n < 12
        || csr.dim != d
        || ys.len() != n
        || ses.len() != n
        || fit.beta.len() != d
        || fit.cov_beta.len() != d * d
        || !fit.tau2.is_finite()
        || fit.tau2 < 0.0
        || !base_tau2.is_finite()
        || base_tau2 <= 0.0
    {
        return fit.cov_beta.clone();
    }

    let mut meat = vec![0.0f64; d * d];
    for a in 0..d {
        meat[a * d + a] = ridge_penalty_at(a, feat_main_end, base_tau2);
    }
    let mut eff_df = 0.0f64;
    for i in 0..n {
        let se = ses[i];
        let y = ys[i];
        if !se.is_finite() || se < 0.0 || !y.is_finite() {
            return fit.cov_beta.clone();
        }
        let denom = se * se + fit.tau2;
        if !denom.is_finite() || denom <= 0.0 {
            return fit.cov_beta.clone();
        }
        let w = 1.0 / denom;
        let start = csr.offsets[i];
        let end = csr.offsets[i + 1];
        let mut pred = 0.0f64;
        let mut qf = 0.0f64;
        for p in start..end {
            let ia = usize::from(csr.idx_buf[p]);
            let va = csr.val_buf[p];
            pred += va * fit.beta[ia];
            let base = ia * d;
            qf += va * va * fit.cov_beta[base + ia];
            for q in (p + 1)..end {
                qf += 2.0 * va * csr.val_buf[q] * fit.cov_beta[base + usize::from(csr.idx_buf[q])];
            }
        }
        let r = y - pred;
        let h_ii = (w * qf.max(0.0)).min(0.85);
        eff_df += h_ii;
        let sig2 = (r * r) / (1.0 - h_ii).max(0.15);
        let coeff = w * w * sig2;
        if !coeff.is_finite() {
            return fit.cov_beta.clone();
        }
        for p in start..end {
            let ia = usize::from(csr.idx_buf[p]);
            let ca = coeff * csr.val_buf[p];
            let row_off = ia * d;
            meat[row_off + ia] += ca * csr.val_buf[p];
            for q in (p + 1)..end {
                let ib = usize::from(csr.idx_buf[q]);
                let v = ca * csr.val_buf[q];
                if ia == ib {
                    meat[row_off + ia] += 2.0 * v;
                } else {
                    let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                    meat[lo * d + hi] += v;
                }
            }
        }
    }
    if !eff_df.is_finite() || (n as f64) <= eff_df + 1.0 {
        return fit.cov_beta.clone();
    }
    for a in 0..d {
        for b in 0..a {
            meat[a * d + b] = meat[b * d + a];
        }
    }

    let b_mat = &fit.cov_beta;
    let mut tmp = vec![0.0f64; d * d];
    for i in 0..d {
        let b_row = i * d;
        let t_row = i * d;
        for k in 0..d {
            let bik = b_mat[b_row + k];
            if bik == 0.0 {
                continue;
            }
            let m_row = k * d;
            for j in 0..d {
                tmp[t_row + j] += bik * meat[m_row + j];
            }
        }
    }
    let mut out = vec![0.0f64; d * d];
    for i in 0..d {
        let t_row = i * d;
        for j in 0..=i {
            let b_row = j * d;
            let mut s = 0.0f64;
            for k in 0..d {
                s += tmp[t_row + k] * b_mat[b_row + k];
            }
            if !s.is_finite() {
                return fit.cov_beta.clone();
            }
            let v = if i == j { s.max(0.0) } else { s };
            out[i * d + j] = v;
            out[j * d + i] = v;
        }
    }
    out
}

/// Strict SPD Cholesky inversion with NaN rejection and adaptive diagonal jitter escalation
/// (never silently clamps a NaN or zero pivot to `1e-9` and explodes off-diagonals by 31,600x!).
pub(super) fn try_cholesky_invert_with_stats(
    a_in: &[f64],
    d: usize,
    stats: &mut CholeskyStats,
) -> Option<Vec<f64>> {
    if d == 0 || a_in.len() < d * d || a_in[..d * d].iter().any(|v| !v.is_finite()) {
        return None;
    }
    let max_diag = (0..d)
        .map(|i| a_in[i * d + i].abs())
        .fold(0.0f64, f64::max)
        .max(1.0);
    let jitters = [0.0, 1e-10, 1e-8, 1e-6, 1e-4, 1e-2];
    let mut l = vec![0.0f64; d * d];
    for (attempt, &j_rel) in jitters.iter().enumerate() {
        let jitter = j_rel * max_diag;
        l.fill(0.0);
        let mut ok = true;
        'outer: for i in 0..d {
            for j in 0..=i {
                let mut sum = a_in[i * d + j];
                if i == j {
                    sum += jitter;
                }
                for k in 0..j {
                    sum -= l[i * d + k] * l[j * d + k];
                }
                if i == j {
                    if !sum.is_finite() || sum <= 1e-12 {
                        ok = false;
                        break 'outer;
                    }
                    l[i * d + j] = sum.sqrt();
                } else {
                    l[i * d + j] = sum / l[j * d + j];
                }
            }
        }
        if !ok {
            continue;
        }
        let mut l_inv = vec![0.0f64; d * d];
        for i in 0..d {
            l_inv[i * d + i] = 1.0 / l[i * d + i];
            for j in (i + 1)..d {
                let mut sum = 0.0;
                for k in i..j {
                    sum -= l[j * d + k] * l_inv[k * d + i];
                }
                l_inv[j * d + i] = sum / l[j * d + j];
            }
        }
        let mut inv = vec![0.0f64; d * d];
        for i in 0..d {
            for j in 0..=i {
                let mut sum = 0.0;
                for k in i..d {
                    sum += l_inv[k * d + i] * l_inv[k * d + j];
                }
                inv[i * d + j] = sum;
                inv[j * d + i] = sum;
            }
        }
        if inv.iter().all(|v| v.is_finite()) {
            if attempt > 0 {
                stats.jitter_escalations += 1;
            }
            return Some(inv);
        }
    }
    None
}

pub fn cholesky_invert_with_stats(a_in: &[f64], d: usize, stats: &mut CholeskyStats) -> Vec<f64> {
    if let Some(inv) = try_cholesky_invert_with_stats(a_in, d, stats) {
        return inv;
    }
    stats.fallbacks += 1;
    // Safe diagonal ridge fallback if input was severely ill-conditioned or contained NaNs
    let mut diag_inv = vec![0.0f64; d * d];
    for i in 0..d {
        let diag = a_in.get(i * d + i).copied().unwrap_or(1.0);
        let safe_d = if diag.is_finite() && diag > 1e-6 {
            diag
        } else {
            1.0
        };
        diag_inv[i * d + i] = 1.0 / safe_d;
    }
    diag_inv
}

pub fn cholesky_invert(a_in: &[f64], d: usize) -> Vec<f64> {
    let mut stats = CholeskyStats::default();
    cholesky_invert_with_stats(a_in, d, &mut stats)
}

#[must_use]
pub fn quad_form_sparse(cov: &[f64], row: &SparseRow, d: usize) -> f64 {
    let m = row.idx.len();
    let mut qf = 0.0;
    for a in 0..m {
        let ia = usize::from(row.idx[a]);
        let va = row.val[a];
        let base = ia * d;
        qf += va * va * cov[base + ia];
        for b in (a + 1)..m {
            qf += 2.0 * va * row.val[b] * cov[base + usize::from(row.idx[b])];
        }
    }
    qf.max(0.0)
}

#[must_use]
pub fn fit_weighted_ridge_sparse_with_options(
    csr: &CsrMatrix,
    ys: &[f64],
    ses: &[f64],
    opts: RidgeOptions,
    feat_main_end: usize,
    stats: &mut CholeskyStats,
) -> RidgeFit {
    let d = csr.dim;
    let n = csr.n_rows;
    let base_tau2 = opts.coef_prior_sd * opts.coef_prior_sd;
    let (init_tau2, min_tau2) = if let Some(init_sd) = opts.residual_init_sd {
        let min_sd = opts.residual_min_sd.unwrap_or(init_sd * 0.5).max(1e-4);
        let i2 = (init_sd * init_sd).max(min_sd * min_sd);
        (i2, min_sd * min_sd)
    } else {
        (base_tau2, base_tau2 * 0.25)
    };
    if n < 4 {
        let mut beta = vec![0.0f64; d];
        if n > 0 {
            beta[0] = ys.iter().sum::<f64>() / (n as f64);
        }
        let mut cov_beta = vec![0.0f64; d * d];
        for j in 0..d {
            cov_beta[j * d + j] = if j == 0 { base_tau2 } else { base_tau2 * 0.25 };
        }
        return RidgeFit {
            beta,
            cov_beta,
            tau2: init_tau2,
            dim: d,
            n_obs: n,
        };
    }

    let mut tau2 = init_tau2;
    let mut beta = vec![0.0f64; d];
    let mut cov_beta = vec![0.0f64; d * d];

    for pass in 0..2 {
        let mut xtwx = vec![0.0f64; d * d];
        let mut xtwy = vec![0.0f64; d];
        for i in 0..n {
            let se = ses[i];
            let w = 1.0 / (se * se + tau2);
            let y = ys[i];
            let start = csr.offsets[i];
            let end = csr.offsets[i + 1];
            for p in start..end {
                let ia = usize::from(csr.idx_buf[p]);
                let wva = w * csr.val_buf[p];
                xtwy[ia] += wva * y;
                xtwx[ia * d + ia] += wva * csr.val_buf[p];
                for q in (p + 1)..end {
                    let ib = usize::from(csr.idx_buf[q]);
                    let w_prod = wva * csr.val_buf[q];
                    if ia == ib {
                        xtwx[ia * d + ia] += 2.0 * w_prod;
                    } else {
                        let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                        xtwx[lo * d + hi] += w_prod;
                    }
                }
            }
        }
        for a in 0..d {
            for b in 0..a {
                xtwx[a * d + b] = xtwx[b * d + a];
            }
            let lam = ridge_penalty_at(a, feat_main_end, base_tau2);
            xtwx[a * d + a] += lam;
        }
        cov_beta = cholesky_invert_with_stats(&xtwx, d, stats);
        beta = vec![0.0f64; d];
        for (a, slot) in beta.iter_mut().enumerate().take(d) {
            let mut s = 0.0;
            let base = a * d;
            for b in 0..d {
                s += cov_beta[base + b] * xtwy[b];
            }
            *slot = s;
        }

        if pass == 0 && n >= 12 {
            let mut loo_var_sum = 0.0;
            let mut se2_sum = 0.0;
            for i in 0..n {
                let start = csr.offsets[i];
                let end = csr.offsets[i + 1];
                let mut pred = 0.0;
                let mut qf = 0.0;
                for p in start..end {
                    let ia = usize::from(csr.idx_buf[p]);
                    let va = csr.val_buf[p];
                    pred += va * beta[ia];
                    let base = ia * d;
                    qf += va * va * cov_beta[base + ia];
                    for q in (p + 1)..end {
                        qf += 2.0
                            * va
                            * csr.val_buf[q]
                            * cov_beta[base + usize::from(csr.idx_buf[q])];
                    }
                }
                let r = ys[i] - pred;
                let se = ses[i];
                let w = 1.0 / (se * se + tau2);
                let hii = (w * qf.max(0.0)).min(0.85);
                // Exact Woodbury identity: E[r_i^2] = (1 - h_ii) * (tau^2 + se_i^2),
                // so `r^2 / (1 - h_ii) - se^2` is unbiased for `tau^2` (NOT `r^2 / (1 - h_ii)^2`!).
                loo_var_sum += (r * r) / (1.0 - hii).max(0.15);
                se2_sum += se * se;
            }
            let raw_var = loo_var_sum / (n as f64) - se2_sum / (n as f64);
            let max_tau2 = (base_tau2 * 4.0).max(min_tau2);
            tau2 = raw_var.clamp(min_tau2, max_tau2);
        }
    }

    RidgeFit {
        beta,
        cov_beta,
        tau2,
        dim: d,
        n_obs: n,
    }
}

#[must_use]
pub fn fit_weighted_ridge_sparse(
    csr: &CsrMatrix,
    ys: &[f64],
    ses: &[f64],
    base_prior_sd: f64,
    feat_main_end: usize,
) -> RidgeFit {
    let mut stats = CholeskyStats::default();
    fit_weighted_ridge_sparse_with_options(
        csr,
        ys,
        ses,
        RidgeOptions::from_prior_sd(base_prior_sd),
        feat_main_end,
        &mut stats,
    )
}

#[must_use]
pub fn predict_ridge_sparse(fit: &RidgeFit, row: &SparseRow) -> (f64, f64) {
    let mut mean = 0.0;
    for (&i, &v) in row.idx.iter().zip(row.val.iter()) {
        mean += v * fit.beta[usize::from(i)];
    }
    let qf = quad_form_sparse(&fit.cov_beta, row, fit.dim);
    (mean, (fit.tau2 + qf).max(1e-8))
}

#[must_use]
pub fn pack_beta_f32(beta: &[f64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(beta.len() * 4);
    for &v in beta {
        out.extend_from_slice(&(v as f32).to_le_bytes());
    }
    out
}

#[must_use]
pub fn pack_cov_upper_f32(cov: &[f64], dim: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity((dim * (dim + 1) / 2) * 4);
    for i in 0..dim {
        let base = i * dim;
        for j in i..dim {
            out.extend_from_slice(&(cov[base + j] as f32).to_le_bytes());
        }
    }
    out
}

/// Decodes a packed little-endian `f32` `beta` BLOB into `Vec<f64>`.
pub fn unpack_beta_f32(bytes: &[u8], dim: usize) -> LabResult<Vec<f64>> {
    if bytes.len() != dim * 4 {
        return Err(LabError::InvalidBlob(format!(
            "beta_f32 byte length {} != expected {} (dim={dim})",
            bytes.len(),
            dim * 4
        )));
    }
    let mut out = Vec::with_capacity(dim);
    for chunk in bytes.as_chunks::<4>().0 {
        let v = f64::from(f32::from_le_bytes(*chunk));
        if !v.is_finite() {
            return Err(LabError::InvalidBlob(
                "non-finite value in unpacked beta_f32".to_owned(),
            ));
        }
        out.push(v);
    }
    Ok(out)
}

/// Decodes a packed upper-triangular little-endian `f32` covariance BLOB into a symmetric `dim x dim` matrix.
pub fn unpack_cov_upper_f32(bytes: &[u8], dim: usize) -> LabResult<Vec<f64>> {
    let expected = (dim * (dim + 1) / 2) * 4;
    if bytes.len() != expected {
        return Err(LabError::InvalidBlob(format!(
            "cov_upper_f32 byte length {} != expected {expected} (dim={dim})",
            bytes.len()
        )));
    }
    let mut cov = vec![0.0f64; dim * dim];
    let mut cursor = 0usize;
    let chunks = bytes.as_chunks::<4>().0;
    for i in 0..dim {
        for j in i..dim {
            let v = f64::from(f32::from_le_bytes(chunks[cursor]));
            if !v.is_finite() {
                return Err(LabError::InvalidBlob(format!(
                    "non-finite value in unpacked cov_upper_f32 at ({i},{j})"
                )));
            }
            cov[i * dim + j] = v;
            cov[j * dim + i] = v;
            cursor += 1;
        }
    }
    Ok(cov)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regularized_hc2_matches_dense_reference_and_applies_leverage_correction() {
        let (d, main_end, prior_sd) = (3usize, 2usize, 10.0f64);
        let (mut xd, mut ys, mut ses) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..16 {
            let f = f64::from(i);
            let (a, b) = (
                if i % 2 == 0 { 1.0 } else { -0.8 },
                if i % 3 == 0 { 1.0 } else { -0.4 },
            );
            let (x1, x2, y, se) = match i {
                0 => (3.5, 0.0, 22.0, 1.0), // high-leverage outlier
                1 => (0.0, 3.0, -5.0, 2.5),
                _ => (
                    a,
                    b,
                    5.0 + 1.7 * a - 0.9 * b + (f * 0.7).sin() * 4.0,
                    1.5 + (f % 4.0),
                ),
            };
            xd.push([1.0, x1, x2]);
            ys.push(y);
            ses.push(se);
        }
        let rows: Vec<SparseRow> = xd
            .iter()
            .map(|r| SparseRow {
                idx: vec![0, 1, 2],
                val: r.to_vec(),
            })
            .collect();
        let csr = pack_csr_matrix(&rows.iter().collect::<Vec<_>>(), d);
        let fit = fit_weighted_ridge_sparse(&csr, &ys, &ses, prior_sd, main_end);
        let got = regularized_hc2_cov_sparse(&csr, &ys, &ses, &fit, prior_sd, main_end);
        let (cb, p2) = (&fit.cov_beta, prior_sd * prior_sd);
        let (mut m2, mut m0) = ([0.0f64; 9], [0.0f64; 9]);
        for (a, lv) in [1e-4, 1.5 / p2, 6.0 / p2].into_iter().enumerate() {
            m2[a * d + a] = lv;
            m0[a * d + a] = lv;
        }
        for i in 0..ys.len() {
            let (x, w) = (xd[i], 1.0 / (ses[i] * ses[i] + fit.tau2));
            let r = ys[i] - (0..d).map(|a| x[a] * fit.beta[a]).sum::<f64>();
            let qf: f64 = (0..d)
                .flat_map(|a| (0..d).map(move |b| x[a] * cb[a * d + b] * x[b]))
                .sum();
            let h = (w * qf.max(0.0)).min(0.85);
            let (s2, s0) = ((r * r) / (1.0 - h).max(0.15), r * r);
            for a in 0..d {
                for b in 0..d {
                    m2[a * d + b] += w * w * s2 * x[a] * x[b];
                    m0[a * d + b] += w * w * s0 * x[a] * x[b];
                }
            }
        }
        let sand = |m: &[f64; 9]| {
            let (mut t, mut o) = ([0.0f64; 9], [0.0f64; 9]);
            for i in 0..d {
                for j in 0..d {
                    t[i * d + j] = (0..d).map(|k| fit.cov_beta[i * d + k] * m[k * d + j]).sum();
                }
            }
            for i in 0..d {
                for j in 0..d {
                    o[i * d + j] = (0..d).map(|k| t[i * d + k] * fit.cov_beta[k * d + j]).sum();
                }
            }
            o
        };
        let (exp2, exp0) = (sand(&m2), sand(&m0));
        for idx in 0..9 {
            assert!((got[idx] - exp2[idx]).abs() < 1e-11, "idx={idx}");
        }
        assert!(
            (got[4] - exp0[4]).abs() > 1e-2,
            "leverage shift missing: {} vs {}",
            got[4],
            exp0[4]
        );
    }
}
