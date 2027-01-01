//! Deterministic keyed RNG streams, Marsaglia-Tsang Gamma / Chi-Squared sampling,
//! strict lower-triangular Cholesky factorization with jitter diagnostics, and correlated
//! parameter vector draws for [`super::select_unified_batch`].

use super::AcqDiagnostics;
use crate::error::{LabError, LabResult};
use crate::surrogate::scoring::Mulberry32;
use std::f64::consts::TAU;

/// Maximum supported dense covariance dimension for Cholesky factorization.
const MAX_CHOLESKY_DIM: usize = 4096;

/// Deterministic keyed RNG stream wrapper so posterior draws, preference weights, challenger
/// retries, and tie-breaking never cross-contaminate one another.
#[derive(Debug, Clone)]
pub struct StreamRng {
    rng: Mulberry32,
    spare_normal: Option<f64>,
}

impl StreamRng {
    #[must_use]
    pub fn from_seed_tag(seed: u64, tag: u64) -> Self {
        let mut x = seed ^ tag.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let mixed = x ^ (x >> 31);
        let folded = (mixed as u32) ^ ((mixed >> 32) as u32);
        Self {
            rng: Mulberry32::new(folded.max(1)),
            spare_normal: None,
        }
    }

    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        self.rng.next_f64()
    }

    /// Standard normal `N(0, 1)` via Box-Muller transform.
    #[inline]
    pub fn next_normal(&mut self) -> f64 {
        if let Some(z) = self.spare_normal.take() {
            return z;
        }
        let u1 = self.rng.next_f64().clamp(1e-12, 1.0 - 1e-12);
        let u2 = self.rng.next_f64();
        let r = (-2.0 * u1.ln()).sqrt();
        let theta = TAU * u2;
        self.spare_normal = Some(r * theta.sin());
        r * theta.cos()
    }

    /// Samples `Gamma(shape, scale = 1)` via Marsaglia-Tsang (exact for `shape > 0`).
    pub fn next_gamma(&mut self, shape: f64) -> f64 {
        if !shape.is_finite() || shape <= 0.0 {
            return 1.0;
        }
        if shape < 1.0 {
            let u = self.next_f64().clamp(1e-12, 1.0 - 1e-12);
            return self.next_gamma(shape + 1.0) * u.powf(1.0 / shape);
        }
        let d = shape - 1.0 / 3.0;
        let c = 1.0 / (9.0 * d).sqrt();
        for _ in 0..1024 {
            let x = self.next_normal();
            let v_root = 1.0 + c * x;
            if v_root <= 0.0 {
                continue;
            }
            let v = v_root * v_root * v_root;
            let u = self.next_f64().clamp(1e-12, 1.0 - 1e-12);
            let x2 = x * x;
            if u < 1.0 - 0.0331 * x2 * x2 {
                return d * v;
            }
            if u.ln() < 0.5 * x2 + d * (1.0 - v + v.ln()) {
                return d * v;
            }
        }
        shape
    }

    /// Samples `ChiSq(df_nu)` (`= 2 * Gamma(df_nu / 2, 1)`).
    pub fn next_chi_sq(&mut self, df_nu: f64) -> f64 {
        2.0 * self.next_gamma(0.5 * df_nu)
    }
}

/// Computes a strict lower-triangular Cholesky factor `L` (`L L^T = cov`) with adaptive relative
/// diagonal jitter escalation and observable diagnostics.
///
/// Validates `dim <= 4096` and `cov.len() == dim * dim` via checked arithmetic (never panics).
pub fn cholesky_lower_with_diagnostics(
    cov: &[f64],
    dim: usize,
    diag: &mut AcqDiagnostics,
) -> LabResult<Vec<f64>> {
    if dim == 0 {
        if !cov.is_empty() {
            return Err(LabError::InvalidFactorSpace(format!(
                "cholesky dim=0 requires empty covariance slice, got len={}",
                cov.len()
            )));
        }
        return Ok(Vec::new());
    }
    if dim > MAX_CHOLESKY_DIM {
        return Err(LabError::InvalidFactorSpace(format!(
            "cholesky dim {dim} exceeds maximum supported {MAX_CHOLESKY_DIM}"
        )));
    }
    let expected = dim.checked_mul(dim).ok_or_else(|| {
        LabError::InvalidFactorSpace(format!("cholesky dim*dim overflow for dim={dim}"))
    })?;
    if cov.len() != expected {
        return Err(LabError::InvalidFactorSpace(format!(
            "cholesky covariance slice length {} != dim*dim ({expected})",
            cov.len()
        )));
    }
    if cov.iter().any(|v| !v.is_finite()) {
        diag.cholesky_fallbacks += 1;
        return Ok(diag_sqrt_fallback(cov, dim, expected));
    }
    let max_diag = (0..dim)
        .map(|i| cov[i * dim + i].abs())
        .fold(0.0f64, f64::max)
        .max(1.0);
    let jitters = [0.0, 1e-10, 1e-8, 1e-6, 1e-4, 1e-2];
    let mut l = vec![0.0f64; expected];
    for (attempt, &j_rel) in jitters.iter().enumerate() {
        let jitter = j_rel * max_diag;
        l.fill(0.0);
        let mut ok = true;
        'rows: for i in 0..dim {
            let row_i = i * dim;
            for j in 0..=i {
                let row_j = j * dim;
                let mut sum = cov[row_i + j];
                if i == j {
                    sum += jitter;
                }
                for k in 0..j {
                    sum -= l[row_i + k] * l[row_j + k];
                }
                if i == j {
                    if !sum.is_finite() || sum <= 1e-14 {
                        ok = false;
                        break 'rows;
                    }
                    l[row_i + j] = sum.sqrt();
                } else {
                    l[row_i + j] = sum / l[row_j + j];
                }
            }
        }
        if ok && l.iter().all(|v| v.is_finite()) {
            if attempt > 0 {
                diag.jitter_escalations += 1;
            }
            return Ok(l);
        }
    }
    diag.cholesky_fallbacks += 1;
    Ok(diag_sqrt_fallback(cov, dim, expected))
}

fn diag_sqrt_fallback(cov: &[f64], dim: usize, expected: usize) -> Vec<f64> {
    let mut l = vec![0.0f64; expected];
    for i in 0..dim {
        let v = cov.get(i * dim + i).copied().unwrap_or(0.0);
        l[i * dim + i] = if v.is_finite() && v > 0.0 {
            v.sqrt()
        } else {
            0.0
        };
    }
    l
}

/// Draws a correlated parameter vector `beta + scale_mult * L * z` from precomputed lower
/// Cholesky factor `l` (`dim x dim`), validating all slice shapes without panicking.
pub fn draw_correlated_vector(
    beta: &[f64],
    l: &[f64],
    dim: usize,
    scale_mult: f64,
    rng: &mut StreamRng,
    z_scratch: &mut [f64],
    out: &mut [f64],
) -> LabResult<()> {
    let expected_l = dim.checked_mul(dim).ok_or_else(|| {
        LabError::InvalidFactorSpace(format!("draw_correlated_vector dim*dim overflow ({dim})"))
    })?;
    if beta.len() != dim || l.len() != expected_l || z_scratch.len() < dim || out.len() != dim {
        return Err(LabError::InvalidFactorSpace(format!(
            "draw_correlated_vector shape mismatch: dim={dim}, beta={}, l={}, z_scratch={}, out={}",
            beta.len(),
            l.len(),
            z_scratch.len(),
            out.len()
        )));
    }
    for z in z_scratch.iter_mut().take(dim) {
        *z = rng.next_normal();
    }
    for i in 0..dim {
        let row = i * dim;
        let mut delta = 0.0;
        for j in 0..=i {
            delta += l[row + j] * z_scratch[j];
        }
        out[i] = beta[i] + scale_mult * delta;
    }
    Ok(())
}
