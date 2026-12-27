use super::hierarchical::p_to_idx;
use super::ridge::cholesky_invert;
use super::types::SparseRow;
use crate::row::{CellOutput, CellUncertaintySummary};


/// Exact `5x5` lower-triangular Cholesky decomposition returning `None` if not strictly SPD.
#[must_use]
pub fn try_cholesky_5x5(a: &[[f64; 5]; 5]) -> Option<[[f64; 5]; 5]> {
    let mut l = [[0.0f64; 5]; 5];
    for i in 0..5 {
        for j in 0..=i {
            let mut sum = a[i][j];
            for k in 0..j {
                sum -= l[i][k] * l[j][k];
            }
            if i == j {
                if sum <= 1e-12 || !sum.is_finite() {
                    return None;
                }
                l[i][j] = sum.sqrt();
            } else {
                l[i][j] = sum / l[j][j];
            }
        }
    }
    Some(l)
}

/// Exact `5x5` lower-triangular Cholesky factor with diagonal jitter fallback.
#[must_use]
pub fn cholesky_5x5(a: &[[f64; 5]; 5]) -> [[f64; 5]; 5] {
    if let Some(l) = try_cholesky_5x5(a) {
        return l;
    }
    let mut out = [[0.0f64; 5]; 5];
    for i in 0..5 {
        out[i][i] = a[i][i].max(1e-10).sqrt();
    }
    out
}

/// Exact Gaussian `5x5` multi-output Co-Kriging conditioning:
/// Given prior mean `mu[5]`, prior covariance `sigma[5][5]`, and optional per-`p`
/// measurements `obs[5]` with observation variances `obs_var[5]` (`INFINITY` if unmeasured),
/// returns `(post_mean[5], post_cov[5][5])`. Measuring `4P` immediately updates `3P, 5P, 6P`!
#[must_use]
pub fn cokriging_update_5p(
    mu: &[f64; 5],
    sigma: &[[f64; 5]; 5],
    obs: &[Option<f64>; 5],
    obs_var: &[f64; 5],
) -> ([f64; 5], [[f64; 5]; 5]) {
    let mut obs_idx = [0usize; 5];
    let mut m = 0usize;
    for i in 0..5 {
        if obs[i].is_some() && obs_var[i].is_finite() && obs_var[i] > 0.0 {
            obs_idx[m] = i;
            m += 1;
        }
    }
    if m == 0 {
        return (*mu, *sigma);
    }

    // Build m x m innovation covariance S = Sigma_{O,O} + diag(obs_var_O)
    let mut s_mat = vec![0.0f64; m * m];
    let mut resid = [0.0f64; 5];
    for a in 0..m {
        let ia = obs_idx[a];
        resid[a] = obs[ia].unwrap_or(mu[ia]) - mu[ia];
        for b in 0..m {
            let ib = obs_idx[b];
            s_mat[a * m + b] = sigma[ia][ib] + if a == b { obs_var[ia].max(1e-8) } else { 0.0 };
        }
    }
    let s_inv = cholesky_invert(&s_mat, m);

    // K = Sigma_{:,O} * S^{-1} (5 x m)
    let mut k_gain = [[0.0f64; 5]; 5];
    for i in 0..5 {
        for a in 0..m {
            let mut sum = 0.0;
            for b in 0..m {
                sum += sigma[i][obs_idx[b]] * s_inv[b * m + a];
            }
            k_gain[i][a] = sum;
        }
    }

    let mut post_mean = *mu;
    for i in 0..5 {
        let mut delta = 0.0;
        for a in 0..m {
            delta += k_gain[i][a] * resid[a];
        }
        post_mean[i] += delta;
    }

    let mut post_cov = *sigma;
    for i in 0..5 {
        for j in i..5 {
            let mut red = 0.0;
            for a in 0..m {
                red += k_gain[i][a] * sigma[obs_idx[a]][j];
            }
            let v = if i == j {
                (sigma[i][j] - red).max(1e-10)
            } else {
                sigma[i][j] - red
            };
            post_cov[i][j] = v;
            post_cov[j][i] = v;
        }
    }
    (post_mean, post_cov)
}

/// Rank-1 Sherman-Morrison update for intra-batch D-optimal equalization:
/// `Cov <- Cov - (Cov x)(Cov x)^T / (noise_var + x^T Cov x)`
pub fn sherman_morrison_update(cov: &mut [f64], row: &SparseRow, dim: usize, noise_var: f64) {
    let mut cx = vec![0.0f64; dim];
    for (&ci, &v) in row.idx.iter().zip(row.val.iter()) {
        let col = usize::from(ci);
        for i in 0..dim {
            cx[i] += cov[i * dim + col] * v;
        }
    }
    let mut qf = 0.0;
    for (&ci, &v) in row.idx.iter().zip(row.val.iter()) {
        qf += v * cx[usize::from(ci)];
    }
    let denom = noise_var.max(1e-8) + qf.max(0.0);
    if denom <= 1e-12 || !denom.is_finite() {
        return;
    }
    let inv_d = 1.0 / denom;
    for i in 0..dim {
        let cxi = cx[i] * inv_d;
        let base = i * dim;
        for j in i..dim {
            let dec = cxi * cx[j];
            cov[base + j] -= dec;
            if i != j {
                cov[j * dim + i] -= dec;
            }
        }
    }
}

/// Pooled cross-cell CRN deal random effects `delta_{p, d}` (shrunk by Empirical Bayes `n/(n+8)`),
/// plus unbiased pooled-alpha paired-CRN `pol0` MFMC parameters `(alpha, r2)` per `(p, channel)`.
/// Channels: `0 = turns` (metric 4), `1 = sd_plus_draw` (metric 7), `2 = dead_ends` (metric 20), `3 = voids` (metric 21).
#[derive(Debug, Clone)]
pub struct CrnControlVariateStats {
    /// `deal_effect[pi][deal_idx][ch]` = shrunk random effect of deal `deal_idx` vs grand deal mean.
    pub deal_effect: [[[f64; 4]; 24]; 5],
    /// `mfmc_alpha[pi][ch]` = conservative pooled cross-cell OLS slope `Cov(Y_hi, Y_lo) / Var(Y_lo)`.
    pub mfmc_alpha: [[f64; 4]; 5],
    /// `mfmc_r2[pi][ch]` = conservative pooled cross-cell `R^2` (capped at `0.75` for variance safety).
    pub mfmc_r2: [[f64; 4]; 5],
}

impl Default for CrnControlVariateStats {
    fn default() -> Self {
        Self {
            deal_effect: [[[0.0; 4]; 24]; 5],
            mfmc_alpha: [[0.0; 4]; 5],
            mfmc_r2: [[0.0; 4]; 5],
        }
    }
}

#[must_use]
pub fn fit_crn_control_variates(
    cells: &[&CellOutput],
) -> CrnControlVariateStats {
    let mut out = CrnControlVariateStats::default();

    // 1. Cross-config CRN deal random effects estimated SOLELY from unconditional `pol0_by_deal[0..24]`
    //    (all 24 deals run unconditionally at Phase 1 -> ZERO stopping-time / winner's-curse selection bias!).
    let mut deal_sum = [[[0.0f64; 4]; 24]; 5];
    let mut deal_cnt = [[0usize; 24]; 5];

    // 2. Pooled cross-cell paired (Sym, Pol0) within-cell deviations for zero-bias MFMC slope
    let mut cov_hl = [[0.0f64; 4]; 5];
    let mut var_h = [[0.0f64; 4]; 5];
    let mut var_l = [[0.0f64; 4]; 5];
    let mut pair_n = [[0usize; 4]; 5];

    // 1. Unconditional `sym_by_deal[0..12]` deal random effects (free CRN centering when `pol0` is disabled!)
    let mut sym_deal_sum = [[[0.0f64; 4]; 12]; 5];
    let mut sym_deal_cnt = [[0usize; 12]; 5];

    for c in cells {
        let pi = p_to_idx(c.uncertainty.players);
        let sym_d = &c.uncertainty.sym_by_deal;
        if sym_d.len() >= 12 {
            let mut mean_12 = [0.0f64; 4];
            let mut cnt_12 = 0usize;
            for d in sym_d.iter().take(12).flatten() {
                for ch in 0..4 {
                    mean_12[ch] += f64::from(d[ch]);
                }
                cnt_12 += 1;
            }
            if cnt_12 == 12 {
                let inv = 1.0 / 12.0;
                for m in &mut mean_12 {
                    *m *= inv;
                }
                for (di, d_opt) in sym_d.iter().enumerate().take(12) {
                    if let Some(d) = d_opt {
                        for ch in 0..4 {
                            sym_deal_sum[pi][di][ch] += f64::from(d[ch]) - mean_12[ch];
                        }
                        sym_deal_cnt[pi][di] += 1;
                    }
                }
            }
        }
        let pol_d = &c.uncertainty.pol0_by_deal;
        if pol_d.len() >= 24 {
            let mut mean_c = [0.0f64; 4];
            let mut cnt_c = 0usize;
            for d in pol_d.iter().take(24).flatten() {
                for ch in 0..4 {
                    mean_c[ch] += f64::from(d[ch]);
                }
                cnt_c += 1;
            }
            if cnt_c == 24 {
                let inv = 1.0 / 24.0;
                for m in &mut mean_c {
                    *m *= inv;
                }
                for (di, d_opt) in pol_d.iter().enumerate().take(24) {
                    if let Some(d) = d_opt {
                        for ch in 0..4 {
                            deal_sum[pi][di][ch] += f64::from(d[ch]) - mean_c[ch];
                        }
                        deal_cnt[pi][di] += 1;
                    }
                }
            }
        }

        let shared = sym_d.len().min(pol_d.len());
        if shared >= 4 {
            let mut mh = [0.0f64; 4];
            let mut ml = [0.0f64; 4];
            let mut cnt = 0usize;
            for di in 0..shared {
                if let (Some(sd), Some(pd)) = (sym_d[di], pol_d[di]) {
                    for ch in 0..4 {
                        mh[ch] += f64::from(sd[ch]);
                        ml[ch] += f64::from(pd[ch]);
                    }
                    cnt += 1;
                }
            }
            if cnt >= 4 {
                let inv = 1.0 / (cnt as f64);
                for ch in 0..4 {
                    mh[ch] *= inv;
                    ml[ch] *= inv;
                }
                for di in 0..shared {
                    if let (Some(sd), Some(pd)) = (sym_d[di], pol_d[di]) {
                        for ch in 0..4 {
                            let dh = f64::from(sd[ch]) - mh[ch];
                            let dl = f64::from(pd[ch]) - ml[ch];
                            cov_hl[pi][ch] += dh * dl;
                            var_h[pi][ch] += dh * dh;
                            var_l[pi][ch] += dl * dl;
                            pair_n[pi][ch] += 1;
                        }
                    }
                }
            }
        }
    }

    for pi in 0..5 {
        for ch in 0..4 {
            if pair_n[pi][ch] >= 24 && var_l[pi][ch] > 1e-8 && var_h[pi][ch] > 1e-8 {
                let r = (cov_hl[pi][ch] / (var_h[pi][ch] * var_l[pi][ch]).sqrt()).clamp(0.0, 0.87);
                let shrink = (pair_n[pi][ch] as f64) / ((pair_n[pi][ch] as f64) + 32.0);
                let alpha = shrink * (cov_hl[pi][ch] / var_l[pi][ch]).clamp(0.0, 1.5);
                let r2 = (shrink * r * r).clamp(0.0, 0.72);
                out.mfmc_alpha[pi][ch] = alpha;
                out.mfmc_r2[pi][ch] = r2;
            }
        }
        // Scale unconditional pol0 deal effects by mfmc_alpha when available; otherwise use direct
        // unconditional `sym_by_deal[0..12]` deal random effects (free CRN centering on Sym scouts!).
        for di in 0..24 {
            let n = deal_cnt[pi][di];
            if n >= 6 && (0..4).any(|ch| out.mfmc_alpha[pi][ch] > 0.0) {
                let shrink = (n as f64) / ((n as f64) + 10.0);
                for ch in 0..4 {
                    let pol_eff = shrink * (deal_sum[pi][di][ch] / (n as f64));
                    out.deal_effect[pi][di][ch] = out.mfmc_alpha[pi][ch] * pol_eff;
                }
            } else if di < 12 && sym_deal_cnt[pi][di] >= 12 {
                let sn = sym_deal_cnt[pi][di] as f64;
                let shrink = sn / (sn + 24.0);
                for ch in 0..4 {
                    out.deal_effect[pi][di][ch] = shrink * (sym_deal_sum[pi][di][ch] / sn);
                }
            }
        }
    }
    out
}

/// Applies unbiased Paired-CRN `pol0` MFMC + unconditional deal-effect centering to a cell's
/// `(turns, sd_plus_draw, dead_ends, voids)` observations and returns `(adjusted_val, se_scale)`.
/// IMPORTANT: Caller must keep `adjusted_val` UNCLAMPED into WLS/Co-Kriging (clamping only
/// posterior predictions) to avoid zero-bound clipping bias `E[max(0, Y - C)] > E[Y]`.
/// Channel indices: `0 = turns`, `1 = sd_plus_draw`, `2 = dead_ends`, `3 = voids`.
#[must_use]
pub fn adjust_cell_with_crn_cv(
    raw_val: f64,
    u: &CellUncertaintySummary,
    cv: &CrnControlVariateStats,
    ch: usize,
) -> (f64, f64) {
    let pi = p_to_idx(u.players);
    // Structurally zero channels (e.g. zero-void rulesets where both Sym and Pol0 are identically 0)
    // should never receive nonzero CV noise!
    if ch != 0
        && raw_val == 0.0
        && u.pol0_means.is_some_and(|pm| pm[ch] == 0.0)
    {
        return (0.0, 1.0);
    }

    let mut val = raw_val;
    let mut var_mult = 1.0f64;

    // 1. Paired-CRN `pol0` MFMC (exact unbiased difference estimator)
    let alpha = cv.mfmc_alpha[pi][ch];
    let r2 = cv.mfmc_r2[pi][ch];
    if alpha > 0.0
        && r2 > 0.02
        && let Some(pol_means) = u.pol0_means
        && u.pol0_games > u.sym_games
        && u.sym_games >= 4
    {
        let shared = u.sym_by_deal.len().min(u.pol0_by_deal.len());
        if shared >= 4 {
            let mut sum_lo_shared = 0.0;
            let mut cnt = 0usize;
            for di in 0..shared {
                if let (Some(_), Some(pd)) = (u.sym_by_deal[di], u.pol0_by_deal[di]) {
                    sum_lo_shared += f64::from(pd[ch]);
                    cnt += 1;
                }
            }
            if cnt >= 4 {
                let mean_lo_shared = sum_lo_shared / (cnt as f64);
                let frac_paired = (cnt as f64) / (u.sym_games.max(cnt) as f64);
                val -= frac_paired * alpha * (mean_lo_shared - pol_means[ch]);
                let extra_frac = ((u.pol0_games - cnt) as f64) / (u.pol0_games as f64);
                let red = (frac_paired * extra_frac * r2).clamp(0.0, 0.65);
                var_mult *= 1.0 - red;
            }
        }
    }

    // 2. Unconditional deal-effect centering on tracked deals `0..24` (when no MFMC already absorbed them)
    if (var_mult - 1.0).abs() < 1e-9 && !u.sym_by_deal.is_empty() && u.sym_games > 0 {
        let mut eff_sum = 0.0;
        let mut cnt = 0usize;
        for (di, d_opt) in u.sym_by_deal.iter().enumerate().take(24) {
            if d_opt.is_some() {
                eff_sum += cv.deal_effect[pi][di][ch];
                cnt += 1;
            }
        }
        if cnt >= 3 && eff_sum.abs() > 1e-9 && !(ch != 0 && raw_val == 0.0 && u.sym_games >= 12) {
            let mean_eff = eff_sum / (u.sym_games.max(cnt) as f64);
            val -= mean_eff;
            var_mult *= 0.94;
        }
    }

    (val, var_mult.clamp(0.30, 1.0).sqrt())
}

/// Bivariate Empirical-Bayes Co-Kriging for discrete skill gap (`exp_minus_clb` or `clb_minus_pol`)
/// using continuous normalized score margin `Delta S` from the SAME duplicate-deal blocks!
/// Explicitly includes the within-match sampling-error correlation `rho_obs` (`s12 = cov_gm + cov_obs_gm`)
/// so same-match sampling luck is NEVER double-counted!
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn bivariate_margin_cokriging(
    mu_g: f64,
    var_g: f64,
    mu_m: f64,
    var_m: f64,
    rho_prior: f64,
    obs_g: f64,
    var_obs_g: f64,
    obs_m: f64,
    var_obs_m: f64,
    rho_obs: f64,
) -> (f64, f64) {
    let rp = rho_prior.clamp(-0.92, 0.92);
    let ro = rho_obs.clamp(-0.95, 0.95);
    let cov_gm = rp * (var_g * var_m).sqrt();
    let vog = var_obs_g.max(1e-8);
    let vom = var_obs_m.max(1e-8);
    let cov_obs_gm = ro * (vog * vom).sqrt();
    let s11 = var_g + vog;
    let s22 = var_m + vom;
    let s12 = cov_gm + cov_obs_gm;
    let det = (s11 * s22 - s12 * s12).max(1e-12);
    let inv11 = s22 / det;
    let inv22 = s11 / det;
    let inv12 = -s12 / det;

    // K_g = [var_g, cov_gm] * S^{-1}
    let k1 = var_g * inv11 + cov_gm * inv12;
    let k2 = var_g * inv12 + cov_gm * inv22;
    let post_g = mu_g + k1 * (obs_g - mu_g) + k2 * (obs_m - mu_m);
    let post_var_g = (var_g - (k1 * var_g + k2 * cov_gm)).max(1e-8);
    (post_g, post_var_g)
}
