use super::cokriging::try_cholesky_5x5;
use super::ridge::cholesky_invert;
use super::types::{CsrMatrix, FeaturePlanSpec, PLAYERS, RidgeFit, SparseRow};
use std::collections::HashMap;


/// One training observation for the pooled two-regime cross-player-count hierarchical ridge.
#[derive(Debug, Clone)]
pub struct PooledObs<'a> {
    pub config_key: &'a str,
    pub base_row: &'a SparseRow,
    pub players: usize,
    pub target: i16,
    pub y: f64,
    pub se: f64,
}

/// Output of the pooled two-regime hierarchical ridge:
/// - `per_p_fits[pi]` (`pi = 0..5` -> `p = 2..6`): exact `dim = base_dim` projections into `LLLab`'s schema
/// - `sigma_tau`: empirical `5x5` cross-player-count residual covariance for exact Co-Kriging
/// - `grand_by_p`: per-player-count observation means
#[derive(Debug, Clone)]
pub struct HierarchicalRidgeResult {
    pub per_p_fits: [RidgeFit; 5],
    pub sigma_tau: [[f64; 5]; 5],
    pub grand_by_p: [f64; 5],
}

#[inline]
pub(super) fn p_to_idx(p: usize) -> usize {
    p.clamp(2, 6) - 2
}

/// Fits a single pooled Two-Regime Hierarchical Ridge model across all 5 player counts:
/// - Rule main effects (`1..target_start`) get shared + linear `p_tilde` slope + 2P duel offset.
/// - Target basis (`target_start..main_end`: linear `z_p` + bounded RBF knots) gets shared curve
///   plus symmetric per-player-count offsets `delta_{p, k}` for every `p in {2,3,4,5,6}`, allowing
///   each player count to form its own nonlinear target curve while borrowing strength where data is scarce.
///
/// Projects `(beta, cov_beta)` algebraically onto each `p`'s `dim = base_dim` space to `< 1e-11`
/// and estimates the `5x5` cross-player-count residual covariance `Sigma_tau` for Co-Kriging.
/// Pre-packed pooled CSR design matrix shared across all 22+ metrics in `fit_surrogate_stage`
/// so the 300k+ historical WAL rows are expanded and packed into CSR ONCE instead of 24 times.
pub struct PooledDesignMatrix {
    pub csr: CsrMatrix,
    pub d_pool: usize,
    pub base_dim: usize,
    pub main_end: usize,
    pub target_basis_len: usize,
    pub target_start: usize,
    pub col_p_int_base: usize,
    pub col_p_target_base: usize,
    pub col_p_slope_base: usize,
    pub col_duel_base: usize,
    pub players: Vec<usize>,
    pub config_keys: Vec<String>,
}

/// Builds a shared `PooledDesignMatrix` once from `(config_key, base_row, players)` tuples.
#[must_use]
pub fn build_pooled_design_matrix(
    rows: &[(String, SparseRow, usize)],
    spec: &FeaturePlanSpec,
) -> PooledDesignMatrix {
    let base_dim = spec.dim;
    let main_end = spec.main_end.min(base_dim);
    let target_basis_len = usize::from(spec.use_cont_target) + spec.target_rbf_knots.len();
    let target_start = main_end.saturating_sub(target_basis_len).max(1);
    let rule_main_count = target_start.saturating_sub(1);
    let col_p_int_base = base_dim;
    let col_p_target_base = col_p_int_base + 4;
    let col_p_slope_base = col_p_target_base + 5 * target_basis_len;
    let col_duel_base = col_p_slope_base + rule_main_count;
    let d_pool = col_duel_base + rule_main_count;

    let p_int_col = |p: usize| -> Option<usize> {
        match p {
            2 => Some(col_p_int_base),
            3 => Some(col_p_int_base + 1),
            5 => Some(col_p_int_base + 2),
            6 => Some(col_p_int_base + 3),
            _ => None,
        }
    };

    let n = rows.len();
    let mut offsets: Vec<usize> = Vec::with_capacity(n + 1);
    let mut idx_buf: Vec<u16> = Vec::with_capacity(n * 24);
    let mut val_buf: Vec<f64> = Vec::with_capacity(n * 24);
    let mut players: Vec<usize> = Vec::with_capacity(n);
    let mut config_keys: Vec<String> = Vec::with_capacity(n);
    offsets.push(0);

    for (cfg_key, base_row, p_raw) in rows {
        let p = (*p_raw).clamp(2, 6);
        let pi = p - 2;
        let p_tilde = ((p as f64) - 4.0) * 0.5;
        let is_duel = p == 2;
        players.push(p);
        config_keys.push(cfg_key.clone());

        idx_buf.extend_from_slice(&base_row.idx);
        val_buf.extend_from_slice(&base_row.val);
        if let Some(ic) = p_int_col(p) {
            idx_buf.push(ic as u16);
            val_buf.push(1.0);
        }
        if target_basis_len > 0 {
            let p_t_off = col_p_target_base + pi * target_basis_len;
            for (&bi, &bv) in base_row.idx.iter().zip(base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= target_start && j < main_end {
                    idx_buf.push((p_t_off + (j - target_start)) as u16);
                    val_buf.push(bv);
                }
            }
        }
        if p_tilde.abs() > 1e-9 {
            for (&bi, &bv) in base_row.idx.iter().zip(base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= 1 && j < target_start {
                    idx_buf.push((col_p_slope_base + (j - 1)) as u16);
                    val_buf.push(bv * p_tilde);
                }
            }
        }
        if is_duel {
            for (&bi, &bv) in base_row.idx.iter().zip(base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= 1 && j < target_start {
                    idx_buf.push((col_duel_base + (j - 1)) as u16);
                    val_buf.push(bv);
                }
            }
        }
        offsets.push(idx_buf.len());
    }

    PooledDesignMatrix {
        csr: CsrMatrix {
            offsets,
            idx_buf,
            val_buf,
            n_rows: n,
            dim: d_pool,
        },
        d_pool,
        base_dim,
        main_end,
        target_basis_len,
        target_start,
        col_p_int_base,
        col_p_target_base,
        col_p_slope_base,
        col_duel_base,
        players,
        config_keys,
    }
}

/// Fits a hierarchical pooled ridge model reusing a pre-built `PooledDesignMatrix` (bit-identical
/// to `fit_hierarchical_ridge_and_project`, with zero per-metric CSR allocations!).
#[must_use]
pub fn fit_hierarchical_ridge_from_design(
    design: &PooledDesignMatrix,
    row_indices: &[usize],
    ys: &[f64],
    ses: &[f64],
    spec: &FeaturePlanSpec,
    base_prior_sd: f64,
    metric_default: f64,
) -> HierarchicalRidgeResult {
    let base_dim = design.base_dim;
    let main_end = design.main_end;
    let target_basis_len = design.target_basis_len;
    let target_start = design.target_start;
    let col_p_int_base = design.col_p_int_base;
    let col_p_target_base = design.col_p_target_base;
    let col_p_slope_base = design.col_p_slope_base;
    let col_duel_base = design.col_duel_base;
    let d_pool = design.d_pool;
    let base_tau2 = base_prior_sd * base_prior_sd;

    let mut grand_sum = [0.0f64; 5];
    let mut grand_cnt = [0usize; 5];
    let mut valid_idx: Vec<usize> = Vec::with_capacity(row_indices.len());
    let mut valid_y: Vec<f64> = Vec::with_capacity(row_indices.len());
    let mut valid_se: Vec<f64> = Vec::with_capacity(row_indices.len());
    for ((&ri, &y), &se) in row_indices.iter().zip(ys.iter()).zip(ses.iter()) {
        if y.is_finite() && se.is_finite() && se > 0.0 {
            let pi = p_to_idx(design.players[ri]);
            grand_sum[pi] += y;
            grand_cnt[pi] += 1;
            valid_idx.push(ri);
            valid_y.push(y);
            valid_se.push(se);
        }
    }
    let n = valid_idx.len();
    let all_mean = if n == 0 {
        metric_default
    } else {
        valid_y.iter().sum::<f64>() / (n as f64)
    };
    let mut grand_by_p = [all_mean; 5];
    for pi in 0..5 {
        if grand_cnt[pi] > 0 {
            grand_by_p[pi] = grand_sum[pi] / (grand_cnt[pi] as f64);
        }
    }

    if n < 8 {
        let mut fits_vec = Vec::with_capacity(5);
        let mut sigma_tau = [[0.0f64; 5]; 5];
        for pi in 0..5 {
            let mut beta = vec![0.0f64; base_dim];
            beta[0] = grand_by_p[pi];
            let mut cov_beta = vec![0.0f64; base_dim * base_dim];
            for j in 0..base_dim {
                cov_beta[j * base_dim + j] = if j == 0 { base_tau2 } else { base_tau2 * 0.25 };
            }
            fits_vec.push(RidgeFit {
                beta,
                cov_beta,
                tau2: base_tau2,
                dim: base_dim,
                n_obs: grand_cnt[pi],
            });
            sigma_tau[pi][pi] = base_tau2;
        }
        let per_p_fits: [RidgeFit; 5] = fits_vec.try_into().expect("5 player counts");
        return HierarchicalRidgeResult {
            per_p_fits,
            sigma_tau,
            grand_by_p,
        };
    }

    let p_int_col = |p: usize| -> Option<usize> {
        match p {
            2 => Some(col_p_int_base),
            3 => Some(col_p_int_base + 1),
            5 => Some(col_p_int_base + 2),
            6 => Some(col_p_int_base + 3),
            _ => None,
        }
    };

    let csr = &design.csr;
    let mut tau2 = base_tau2;
    let mut beta = vec![0.0f64; d_pool];
    let mut cov_beta = vec![0.0f64; d_pool * d_pool];
    let mut loo_resids: Vec<f64> = vec![0.0f64; n];

    for pass in 0..2 {
        let mut xtwx = vec![0.0f64; d_pool * d_pool];
        let mut xtwy = vec![0.0f64; d_pool];
        for k in 0..n {
            let ri = valid_idx[k];
            let se = valid_se[k];
            let w = 1.0 / (se * se + tau2);
            let y = valid_y[k];
            let start = csr.offsets[ri];
            let end = csr.offsets[ri + 1];
            for a in start..end {
                let ia = usize::from(csr.idx_buf[a]);
                let wva = w * csr.val_buf[a];
                xtwy[ia] += wva * y;
                xtwx[ia * d_pool + ia] += wva * csr.val_buf[a];
                for b in (a + 1)..end {
                    let ib = usize::from(csr.idx_buf[b]);
                    let w_prod = wva * csr.val_buf[b];
                    if ia == ib {
                        xtwx[ia * d_pool + ia] += 2.0 * w_prod;
                    } else {
                        let (lo, hi) = if ia < ib { (ia, ib) } else { (ib, ia) };
                        xtwx[lo * d_pool + hi] += w_prod;
                    }
                }
            }
        }
        for a in 0..d_pool {
            for b in 0..a {
                xtwx[a * d_pool + b] = xtwx[b * d_pool + a];
            }
            let lam = if a == 0 {
                1e-4
            } else if a < main_end {
                1.5 / base_tau2
            } else if a < base_dim {
                6.0 / base_tau2
            } else if a < col_p_target_base {
                0.4 / base_tau2
            } else if a < col_p_slope_base {
                let rel_k = (a - col_p_target_base) % target_basis_len.max(1);
                if spec.use_cont_target && rel_k == 0 {
                    1.5 / base_tau2
                } else {
                    0.8 / base_tau2
                }
            } else {
                3.5 / base_tau2
            };
            xtwx[a * d_pool + a] += lam;
        }
        cov_beta = cholesky_invert(&xtwx, d_pool);
        beta = vec![0.0f64; d_pool];
        for (a, slot) in beta.iter_mut().enumerate().take(d_pool) {
            let mut s = 0.0;
            let base = a * d_pool;
            for b in 0..d_pool {
                s += cov_beta[base + b] * xtwy[b];
            }
            *slot = s;
        }

        // Populate `loo_resids` for all `n >= 8` so `Sigma_tau` is never corrupted by all-zero
        // residuals when `8 <= n < 12`, while keeping `tau2` EB updates gated to `n >= 12`.
        let mut loo_var_sum = 0.0;
        let mut se2_sum = 0.0;
        for k in 0..n {
            let ri = valid_idx[k];
            let start = csr.offsets[ri];
            let end = csr.offsets[ri + 1];
            let mut pred = 0.0;
            let mut qf = 0.0;
            for a in start..end {
                let ia = usize::from(csr.idx_buf[a]);
                let va = csr.val_buf[a];
                pred += va * beta[ia];
                let base = ia * d_pool;
                qf += va * va * cov_beta[base + ia];
                for b in (a + 1)..end {
                    qf += 2.0
                        * va
                        * csr.val_buf[b]
                        * cov_beta[base + usize::from(csr.idx_buf[b])];
                }
            }
            let r = valid_y[k] - pred;
            let se = valid_se[k];
            let w = 1.0 / (se * se + tau2);
            let hii = (w * qf.max(0.0)).min(0.85);
            let inv_1mh = 1.0 / (1.0 - hii).max(0.15);
            loo_resids[k] = r * inv_1mh.sqrt();
            loo_var_sum += (r * r) * inv_1mh;
            se2_sum += se * se;
        }
        if pass == 0 && n >= 12 {
            let raw_var = loo_var_sum / (n as f64) - se2_sum / (n as f64);
            tau2 = raw_var.clamp((base_tau2 * 0.05).max(1e-6), base_tau2 * 4.0);
        }
    }

    let sigma_tau = estimate_cross_p_residual_cov_indexed(
        &valid_idx,
        &valid_se,
        &design.players,
        &design.config_keys,
        &loo_resids,
        tau2,
        base_tau2,
    );

    let mut fits_vec: Vec<RidgeFit> = Vec::with_capacity(5);
    for (pi, &p) in PLAYERS.iter().enumerate() {
        let p_tilde = ((p as f64) - 4.0) * 0.5;
        let is_duel = p == 2;
        let mut col_terms: Vec<[(usize, f64); 3]> = vec![[(0, 0.0); 3]; base_dim];
        let mut col_len: Vec<usize> = vec![0usize; base_dim];

        for j in 0..base_dim {
            let mut k = 0usize;
            col_terms[j][k] = (j, 1.0);
            k += 1;
            if j == 0 {
                if let Some(ic) = p_int_col(p) {
                    col_terms[j][k] = (ic, 1.0);
                    k += 1;
                }
            } else if j < target_start {
                if p_tilde.abs() > 1e-9 {
                    col_terms[j][k] = (col_p_slope_base + (j - 1), p_tilde);
                    k += 1;
                }
                if is_duel {
                    col_terms[j][k] = (col_duel_base + (j - 1), 1.0);
                    k += 1;
                }
            } else if j < main_end {
                let p_t_col = col_p_target_base + pi * target_basis_len + (j - target_start);
                col_terms[j][k] = (p_t_col, 1.0);
                k += 1;
            }
            col_len[j] = k;
        }

        let mut beta_p = vec![0.0f64; base_dim];
        for j in 0..base_dim {
            let mut s = 0.0;
            for &(r, w) in &col_terms[j][..col_len[j]] {
                s += w * beta[r];
            }
            beta_p[j] = s;
        }

        let mut cov_p = vec![0.0f64; base_dim * base_dim];
        for j in 0..base_dim {
            let tj = &col_terms[j][..col_len[j]];
            for k in j..base_dim {
                let tk = &col_terms[k][..col_len[k]];
                let mut s = 0.0;
                for &(r, wr) in tj {
                    let row_base = r * d_pool;
                    for &(c, wc) in tk {
                        s += wr * wc * cov_beta[row_base + c];
                    }
                }
                cov_p[j * base_dim + k] = s;
                cov_p[k * base_dim + j] = s;
            }
        }

        fits_vec.push(RidgeFit {
            beta: beta_p,
            cov_beta: cov_p,
            tau2: sigma_tau[pi][pi].max(1e-8),
            dim: base_dim,
            n_obs: n,
        });
    }

    let per_p_fits: [RidgeFit; 5] = fits_vec.try_into().expect("5 player counts");
    HierarchicalRidgeResult {
        per_p_fits,
        sigma_tau,
        grand_by_p,
    }
}

pub(super) fn estimate_cross_p_residual_cov_indexed(
    valid_idx: &[usize],
    valid_se: &[f64],
    players: &[usize],
    config_keys: &[String],
    loo_resids: &[f64],
    pooled_tau2: f64,
    base_tau2: f64,
) -> [[f64; 5]; 5] {
    let mut diag_ss = [0.0f64; 5];
    let mut diag_se2 = [0.0f64; 5];
    let mut diag_cnt = [0usize; 5];
    let mut by_cfg: HashMap<&str, [(f64, usize); 5]> = HashMap::new();

    for (k, &ri) in valid_idx.iter().enumerate() {
        let pi = p_to_idx(players[ri]);
        let r = loo_resids[k];
        let se = valid_se[k];
        diag_ss[pi] += r * r;
        diag_se2[pi] += se * se;
        diag_cnt[pi] += 1;
        let entry = by_cfg.entry(config_keys[ri].as_str()).or_insert([(0.0, 0); 5]);
        entry[pi].0 += r;
        entry[pi].1 += 1;
    }

    let mut diag_var = [pooled_tau2; 5];
    for pi in 0..5 {
        if diag_cnt[pi] >= 8 {
            let n = diag_cnt[pi] as f64;
            let raw = (diag_ss[pi] - diag_se2[pi]) / n;
            let shrink = n / (n + 12.0);
            diag_var[pi] = (shrink * raw + (1.0 - shrink) * pooled_tau2)
                .clamp(base_tau2 * 0.20, base_tau2 * 4.0);
        }
    }

    let mut pair_prod = [[0.0f64; 5]; 5];
    let mut pair_cnt = [[0usize; 5]; 5];
    for res in by_cfg.values() {
        for a in 0..5 {
            if res[a].1 == 0 {
                continue;
            }
            let ra = res[a].0 / (res[a].1 as f64);
            for b in (a + 1)..5 {
                if res[b].1 == 0 {
                    continue;
                }
                let rb = res[b].0 / (res[b].1 as f64);
                pair_prod[a][b] += ra * rb;
                pair_cnt[a][b] += 1;
            }
        }
    }

    let mut sigma = [[0.0f64; 5]; 5];
    for a in 0..5 {
        sigma[a][a] = diag_var[a];
        for b in (a + 1)..5 {
            let c = pair_cnt[a][b];
            if c >= 4 {
                let cov_raw = pair_prod[a][b] / (c as f64);
                let denom = (diag_var[a] * diag_var[b]).sqrt().max(1e-9);
                let r_raw = (cov_raw / denom).clamp(-0.92, 0.92);
                let shrink = (c as f64) / ((c as f64) + 15.0);
                let r = (shrink * r_raw).clamp(-0.88, 0.88);
                let cov_ab = r * denom;
                sigma[a][b] = cov_ab;
                sigma[b][a] = cov_ab;
            }
        }
    }

    for _ in 0..6 {
        if try_cholesky_5x5(&sigma).is_some() {
            return sigma;
        }
        for (a, row) in sigma.iter_mut().enumerate() {
            for (b, val) in row.iter_mut().enumerate() {
                if a != b {
                    *val *= 0.75;
                }
            }
        }
    }
    let mut fallback = [[0.0f64; 5]; 5];
    for a in 0..5 {
        fallback[a][a] = diag_var[a];
    }
    fallback
}
