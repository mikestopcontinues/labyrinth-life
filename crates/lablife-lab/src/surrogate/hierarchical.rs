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

/// Pre-packed pooled CSR design matrix shared across all 22+ metrics in `fit_surrogate_stage`
/// so historical WAL rows are expanded and packed into CSR once instead of 24 times.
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

#[inline]
pub(super) fn p_to_idx(p: usize) -> usize {
    p.clamp(2, 6) - 2
}

/// Single point of locality for the pooled two-regime column layout:
/// `[0..base_dim)` shared base features, `[base_dim..+4)` player intercepts (`p in {2,3,5,6}`),
/// `[col_p_target_base..+5*target_basis_len)` per-`p` target basis offsets,
/// `[col_p_slope_base..+rule_main_count)` linear `p`-slope * rule mains,
/// `[col_duel_base..+rule_main_count)` 2P duel offset * rule mains.
#[derive(Debug, Clone, Copy)]
struct PooledLayout {
    base_dim: usize,
    main_end: usize,
    target_basis_len: usize,
    target_start: usize,
    col_p_int_base: usize,
    col_p_target_base: usize,
    col_p_slope_base: usize,
    col_duel_base: usize,
    d_pool: usize,
    use_cont_target: bool,
}

impl PooledLayout {
    fn from_spec(spec: &FeaturePlanSpec) -> Self {
        let base_dim = spec.dim;
        let main_end = spec.main_end.min(base_dim);
        let target_basis_len = usize::from(spec.use_cont_target) + spec.target_rbf_knots.len();
        let target_start = main_end.saturating_sub(target_basis_len).max(1);
        let rule_main_count = target_start.saturating_sub(1);
        let col_p_int_base = base_dim;
        let col_p_target_base = col_p_int_base + 4;
        let col_p_slope_base = col_p_target_base + 5 * target_basis_len;
        let col_duel_base = col_p_slope_base + rule_main_count;
        Self {
            base_dim,
            main_end,
            target_basis_len,
            target_start,
            col_p_int_base,
            col_p_target_base,
            col_p_slope_base,
            col_duel_base,
            d_pool: col_duel_base + rule_main_count,
            use_cont_target: spec.use_cont_target,
        }
    }

    const fn from_design(d: &PooledDesignMatrix, spec: &FeaturePlanSpec) -> Self {
        Self {
            base_dim: d.base_dim,
            main_end: d.main_end,
            target_basis_len: d.target_basis_len,
            target_start: d.target_start,
            col_p_int_base: d.col_p_int_base,
            col_p_target_base: d.col_p_target_base,
            col_p_slope_base: d.col_p_slope_base,
            col_duel_base: d.col_duel_base,
            d_pool: d.d_pool,
            use_cont_target: spec.use_cont_target,
        }
    }

    const fn p_int_col(self, p: usize) -> Option<usize> {
        match p {
            2 => Some(self.col_p_int_base),
            3 => Some(self.col_p_int_base + 1),
            5 => Some(self.col_p_int_base + 2),
            6 => Some(self.col_p_int_base + 3),
            _ => None,
        }
    }

    fn expand_row_into(
        self,
        base: &SparseRow,
        p_raw: usize,
        idx: &mut Vec<u16>,
        val: &mut Vec<f64>,
    ) {
        let p = p_raw.clamp(2, 6);
        let p_tilde = ((p as f64) - 4.0) * 0.5;
        idx.extend_from_slice(&base.idx);
        val.extend_from_slice(&base.val);
        if let Some(ic) = self.p_int_col(p) {
            idx.push(ic as u16);
            val.push(1.0);
        }
        if self.target_basis_len > 0 {
            let p_t_off = self.col_p_target_base + (p - 2) * self.target_basis_len;
            for (&bi, &bv) in base.idx.iter().zip(base.val.iter()) {
                let j = usize::from(bi);
                if j >= self.target_start && j < self.main_end {
                    idx.push((p_t_off + (j - self.target_start)) as u16);
                    val.push(bv);
                }
            }
        }
        let mut push_rule_mains = |col_base: usize, scale: f64| {
            for (&bi, &bv) in base.idx.iter().zip(base.val.iter()) {
                let j = usize::from(bi);
                if j >= 1 && j < self.target_start {
                    idx.push((col_base + (j - 1)) as u16);
                    val.push(bv * scale);
                }
            }
        };
        if p_tilde.abs() > 1e-9 {
            push_rule_mains(self.col_p_slope_base, p_tilde);
        }
        if p == 2 {
            push_rule_mains(self.col_duel_base, 1.0);
        }
    }

    fn pack_csr<'a>(
        self,
        rows: impl ExactSizeIterator<Item = (&'a SparseRow, usize)>,
    ) -> CsrMatrix {
        let n = rows.len();
        let mut offsets = Vec::with_capacity(n + 1);
        let mut idx_buf = Vec::with_capacity(n * 24);
        let mut val_buf = Vec::with_capacity(n * 24);
        offsets.push(0);
        for (base_row, p_raw) in rows {
            self.expand_row_into(base_row, p_raw, &mut idx_buf, &mut val_buf);
            offsets.push(idx_buf.len());
        }
        CsrMatrix {
            offsets,
            idx_buf,
            val_buf,
            n_rows: n,
            dim: self.d_pool,
        }
    }

    fn penalty_for_col(self, col: usize, base_tau2: f64) -> f64 {
        if col == 0 {
            1e-4
        } else if col < self.main_end {
            1.5 / base_tau2
        } else if col < self.base_dim {
            6.0 / base_tau2
        } else if col < self.col_p_target_base {
            0.4 / base_tau2
        } else if col < self.col_p_slope_base {
            let rel_k = (col - self.col_p_target_base) % self.target_basis_len.max(1);
            if self.use_cont_target && rel_k == 0 {
                1.5 / base_tau2
            } else {
                0.8 / base_tau2
            }
        } else {
            3.5 / base_tau2
        }
    }

    fn prior_fallback(
        self,
        grand_by_p: [f64; 5],
        grand_cnt: [usize; 5],
        base_tau2: f64,
    ) -> HierarchicalRidgeResult {
        let mut sigma_tau = [[0.0f64; 5]; 5];
        let per_p_fits = std::array::from_fn(|pi| {
            let mut beta = vec![0.0f64; self.base_dim];
            beta[0] = grand_by_p[pi];
            let mut cov_beta = vec![0.0f64; self.base_dim * self.base_dim];
            for j in 0..self.base_dim {
                cov_beta[j * self.base_dim + j] = if j == 0 { base_tau2 } else { base_tau2 * 0.25 };
            }
            sigma_tau[pi][pi] = base_tau2;
            RidgeFit {
                beta,
                cov_beta,
                tau2: base_tau2,
                dim: self.base_dim,
                n_obs: grand_cnt[pi],
            }
        });
        HierarchicalRidgeResult {
            per_p_fits,
            sigma_tau,
            grand_by_p,
        }
    }

    /// Projects `(beta, cov_beta)` algebraically onto each player count's `dim = base_dim` schema
    /// using the exact sparse linear map `P_p` (at most 3 nonzeros per column).
    fn project_per_p(
        self,
        beta: &[f64],
        cov_beta: &[f64],
        sigma_tau: &[[f64; 5]; 5],
        n_obs: usize,
    ) -> [RidgeFit; 5] {
        std::array::from_fn(|pi| {
            let p = PLAYERS[pi];
            let p_tilde = ((p as f64) - 4.0) * 0.5;
            let cols: Vec<([(usize, f64); 3], usize)> = (0..self.base_dim)
                .map(|j| {
                    let mut terms = [(j, 1.0), (0, 0.0), (0, 0.0)];
                    let mut k = 1usize;
                    if j == 0 {
                        if let Some(ic) = self.p_int_col(p) {
                            terms[k] = (ic, 1.0);
                            k += 1;
                        }
                    } else if j < self.target_start {
                        if p_tilde.abs() > 1e-9 {
                            terms[k] = (self.col_p_slope_base + (j - 1), p_tilde);
                            k += 1;
                        }
                        if p == 2 {
                            terms[k] = (self.col_duel_base + (j - 1), 1.0);
                            k += 1;
                        }
                    } else if j < self.main_end {
                        terms[k] = (
                            self.col_p_target_base
                                + pi * self.target_basis_len
                                + (j - self.target_start),
                            1.0,
                        );
                        k += 1;
                    }
                    (terms, k)
                })
                .collect();

            let beta_p: Vec<f64> = cols
                .iter()
                .map(|(t, len)| t[..*len].iter().map(|&(r, w)| w * beta[r]).sum())
                .collect();

            let mut cov_p = vec![0.0f64; self.base_dim * self.base_dim];
            for j in 0..self.base_dim {
                let tj = &cols[j].0[..cols[j].1];
                for k in j..self.base_dim {
                    let tk = &cols[k].0[..cols[k].1];
                    let mut s = 0.0;
                    for &(r, wr) in tj {
                        let row_base = r * self.d_pool;
                        for &(c, wc) in tk {
                            s += wr * wc * cov_beta[row_base + c];
                        }
                    }
                    cov_p[j * self.base_dim + k] = s;
                    cov_p[k * self.base_dim + j] = s;
                }
            }
            RidgeFit {
                beta: beta_p,
                cov_beta: cov_p,
                tau2: sigma_tau[pi][pi].max(1e-8),
                dim: self.base_dim,
                n_obs,
            }
        })
    }
}

struct ValidSamples<'a> {
    row_indices: Option<&'a [usize]>,
    y: &'a [f64],
    se: &'a [f64],
}

/// Shared two-pass EB weighted ridge solver over a packed pooled `CsrMatrix`.
/// When `samples.row_indices` is `None`, observation `k` maps to CSR row `k`.
fn solve_pooled_ridge_core(
    layout: PooledLayout,
    csr: &CsrMatrix,
    samples: &ValidSamples<'_>,
    base_tau2: f64,
) -> (Vec<f64>, Vec<f64>, Vec<f64>, f64) {
    let n = samples.y.len();
    let d_pool = layout.d_pool;
    let mut tau2 = base_tau2;
    let mut beta = vec![0.0f64; d_pool];
    let mut cov_beta = vec![0.0f64; d_pool * d_pool];
    let mut loo_resids = vec![0.0f64; n];

    for pass in 0..2 {
        let mut xtwx = vec![0.0f64; d_pool * d_pool];
        let mut xtwy = vec![0.0f64; d_pool];
        for k in 0..n {
            let ri = samples.row_indices.map_or(k, |idx| idx[k]);
            let w = 1.0 / (samples.se[k] * samples.se[k] + tau2);
            let y = samples.y[k];
            let (start, end) = (csr.offsets[ri], csr.offsets[ri + 1]);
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
            xtwx[a * d_pool + a] += layout.penalty_for_col(a, base_tau2);
        }
        cov_beta = cholesky_invert(&xtwx, d_pool);
        beta = (0..d_pool)
            .map(|a| {
                let base = a * d_pool;
                (0..d_pool).map(|b| cov_beta[base + b] * xtwy[b]).sum()
            })
            .collect();

        // Populate `loo_resids` for all `n >= 8` so `Sigma_tau` is never corrupted by zeros
        // when `8 <= n < 12`, while keeping `tau2` EB updates gated to `n >= 12`.
        let (mut loo_var_sum, mut se2_sum) = (0.0, 0.0);
        for k in 0..n {
            let ri = samples.row_indices.map_or(k, |idx| idx[k]);
            let (start, end) = (csr.offsets[ri], csr.offsets[ri + 1]);
            let (mut pred, mut qf) = (0.0, 0.0);
            for a in start..end {
                let ia = usize::from(csr.idx_buf[a]);
                let va = csr.val_buf[a];
                pred += va * beta[ia];
                let base = ia * d_pool;
                qf += va * va * cov_beta[base + ia];
                for b in (a + 1)..end {
                    qf += 2.0 * va * csr.val_buf[b] * cov_beta[base + usize::from(csr.idx_buf[b])];
                }
            }
            let r = samples.y[k] - pred;
            let se2 = samples.se[k] * samples.se[k];
            let hii = (qf.max(0.0) / (se2 + tau2)).min(0.85);
            let inv_1mh = 1.0 / (1.0 - hii).max(0.15);
            loo_resids[k] = r * inv_1mh.sqrt();
            loo_var_sum += (r * r) * inv_1mh;
            se2_sum += se2;
        }
        if pass == 0 && n >= 12 {
            let raw_var = loo_var_sum / (n as f64) - se2_sum / (n as f64);
            tau2 = raw_var.clamp((base_tau2 * 0.05).max(1e-6), base_tau2 * 4.0);
        }
    }
    (beta, cov_beta, loo_resids, tau2)
}

/// Estimates the `5x5` cross-player-count residual covariance matrix `Sigma_tau` from configs
/// measured at multiple player counts, shrunk cleanly toward a positive-definite diagonal.
fn estimate_cross_p_residual_cov<'a>(
    entries: impl Iterator<Item = (usize, &'a str, f64, f64)>,
    pooled_tau2: f64,
    base_tau2: f64,
) -> [[f64; 5]; 5] {
    let (mut diag_ss, mut diag_se2, mut diag_cnt) = ([0.0f64; 5], [0.0f64; 5], [0usize; 5]);
    let mut by_cfg: HashMap<&'a str, [(f64, usize); 5]> = HashMap::new();
    for (players, config_key, se, r) in entries {
        let pi = p_to_idx(players);
        diag_ss[pi] += r * r;
        diag_se2[pi] += se * se;
        diag_cnt[pi] += 1;
        let entry = by_cfg.entry(config_key).or_insert([(0.0, 0); 5]);
        entry[pi].0 += r;
        entry[pi].1 += 1;
    }

    let diag_var: [f64; 5] = std::array::from_fn(|pi| {
        if diag_cnt[pi] >= 8 {
            let n = diag_cnt[pi] as f64;
            let raw = (diag_ss[pi] - diag_se2[pi]) / n;
            let shrink = n / (n + 12.0);
            (shrink * raw + (1.0 - shrink) * pooled_tau2).clamp(base_tau2 * 0.20, base_tau2 * 4.0)
        } else {
            pooled_tau2
        }
    });

    let (mut pair_prod, mut pair_cnt) = ([[0.0f64; 5]; 5], [[0usize; 5]; 5]);
    for res in by_cfg.values() {
        for a in 0..5 {
            if res[a].1 == 0 {
                continue;
            }
            let ra = res[a].0 / (res[a].1 as f64);
            for b in (a + 1)..5 {
                if res[b].1 > 0 {
                    pair_prod[a][b] += ra * (res[b].0 / (res[b].1 as f64));
                    pair_cnt[a][b] += 1;
                }
            }
        }
    }

    let mut sigma = [[0.0f64; 5]; 5];
    for a in 0..5 {
        sigma[a][a] = diag_var[a];
        for b in (a + 1)..5 {
            let c = pair_cnt[a][b];
            if c >= 4 {
                let denom = (diag_var[a] * diag_var[b]).sqrt().max(1e-9);
                let r_raw = ((pair_prod[a][b] / (c as f64)) / denom).clamp(-0.92, 0.92);
                let cov_ab =
                    (((c as f64) / ((c as f64) + 15.0)) * r_raw).clamp(-0.88, 0.88) * denom;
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

fn summarize_grand_by_p(sum: [f64; 5], cnt: [usize; 5], valid_y: &[f64], default: f64) -> [f64; 5] {
    let all_mean = if valid_y.is_empty() {
        default
    } else {
        valid_y.iter().sum::<f64>() / (valid_y.len() as f64)
    };
    std::array::from_fn(|pi| {
        if cnt[pi] > 0 {
            sum[pi] / (cnt[pi] as f64)
        } else {
            all_mean
        }
    })
}

fn solve_and_project_csr<'a>(
    layout: PooledLayout,
    csr: &CsrMatrix,
    samples: &ValidSamples<'_>,
    meta: impl Iterator<Item = (usize, &'a str)>,
    base_tau2: f64,
    grand_by_p: [f64; 5],
) -> HierarchicalRidgeResult {
    let (beta, cov_beta, loo_resids, tau2) =
        solve_pooled_ridge_core(layout, csr, samples, base_tau2);
    let sigma_tau = estimate_cross_p_residual_cov(
        meta.enumerate()
            .map(|(k, (p, ck))| (p, ck, samples.se[k], loo_resids[k])),
        tau2,
        base_tau2,
    );
    let per_p_fits = layout.project_per_p(&beta, &cov_beta, &sigma_tau, samples.y.len());
    HierarchicalRidgeResult {
        per_p_fits,
        sigma_tau,
        grand_by_p,
    }
}

/// Builds a shared `PooledDesignMatrix` once from `(config_key, base_row, players)` tuples.
#[must_use]
pub fn build_pooled_design_matrix(
    rows: &[(String, SparseRow, usize)],
    spec: &FeaturePlanSpec,
) -> PooledDesignMatrix {
    let layout = PooledLayout::from_spec(spec);
    let csr = layout.pack_csr(rows.iter().map(|(_, base, p)| (base, *p)));
    let players = rows.iter().map(|(_, _, p)| (*p).clamp(2, 6)).collect();
    let config_keys = rows.iter().map(|(k, _, _)| k.clone()).collect();
    PooledDesignMatrix {
        csr,
        d_pool: layout.d_pool,
        base_dim: layout.base_dim,
        main_end: layout.main_end,
        target_basis_len: layout.target_basis_len,
        target_start: layout.target_start,
        col_p_int_base: layout.col_p_int_base,
        col_p_target_base: layout.col_p_target_base,
        col_p_slope_base: layout.col_p_slope_base,
        col_duel_base: layout.col_duel_base,
        players,
        config_keys,
    }
}

/// Fits a hierarchical pooled ridge model reusing a pre-built `PooledDesignMatrix` (bit-identical
/// to `fit_hierarchical_ridge_and_project`, with zero per-metric CSR allocations).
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
    let layout = PooledLayout::from_design(design, spec);
    let base_tau2 = base_prior_sd * base_prior_sd;
    let (mut grand_sum, mut grand_cnt) = ([0.0f64; 5], [0usize; 5]);
    let mut valid_idx = Vec::with_capacity(row_indices.len());
    let mut valid_y = Vec::with_capacity(row_indices.len());
    let mut valid_se = Vec::with_capacity(row_indices.len());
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
    let grand_by_p = summarize_grand_by_p(grand_sum, grand_cnt, &valid_y, metric_default);
    if valid_idx.len() < 8 {
        return layout.prior_fallback(grand_by_p, grand_cnt, base_tau2);
    }
    solve_and_project_csr(
        layout,
        &design.csr,
        &ValidSamples {
            row_indices: Some(&valid_idx),
            y: &valid_y,
            se: &valid_se,
        },
        valid_idx
            .iter()
            .map(|&ri| (design.players[ri], design.config_keys[ri].as_str())),
        base_tau2,
        grand_by_p,
    )
}

/// Fits a single pooled Two-Regime Hierarchical Ridge model across all 5 player counts,
/// projects `(beta, cov_beta)` algebraically onto each `p`'s `dim = base_dim` space to `< 1e-11`,
/// and estimates the `5x5` cross-player-count residual covariance `Sigma_tau` for Co-Kriging.
#[must_use]
pub fn fit_hierarchical_ridge_and_project(
    obs: &[PooledObs<'_>],
    spec: &FeaturePlanSpec,
    base_prior_sd: f64,
    metric_default: f64,
) -> HierarchicalRidgeResult {
    let layout = PooledLayout::from_spec(spec);
    let base_tau2 = base_prior_sd * base_prior_sd;
    let (mut grand_sum, mut grand_cnt) = ([0.0f64; 5], [0usize; 5]);
    let mut valid_obs: Vec<&PooledObs<'_>> = Vec::with_capacity(obs.len());
    let mut valid_y = Vec::with_capacity(obs.len());
    let mut valid_se = Vec::with_capacity(obs.len());
    for o in obs {
        if o.y.is_finite() && o.se.is_finite() && o.se > 0.0 {
            let pi = p_to_idx(o.players);
            grand_sum[pi] += o.y;
            grand_cnt[pi] += 1;
            valid_obs.push(o);
            valid_y.push(o.y);
            valid_se.push(o.se);
        }
    }
    let grand_by_p = summarize_grand_by_p(grand_sum, grand_cnt, &valid_y, metric_default);
    if valid_obs.len() < 8 {
        return layout.prior_fallback(grand_by_p, grand_cnt, base_tau2);
    }
    let csr = layout.pack_csr(valid_obs.iter().map(|o| (o.base_row, o.players)));
    solve_and_project_csr(
        layout,
        &csr,
        &ValidSamples {
            row_indices: None,
            y: &valid_y,
            se: &valid_se,
        },
        valid_obs.iter().map(|o| (o.players, o.config_key)),
        base_tau2,
        grand_by_p,
    )
}
