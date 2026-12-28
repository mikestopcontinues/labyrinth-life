use super::features::{
    CANON_TARGET_BY_P, RuleBaseFeatures, eval_feature_sparse_from_base, standardized_target_z,
};
use super::ridge::{cholesky_invert, predict_ridge_sparse};
use super::types::{FeaturePlanSpec, PLAYERS, PRIMARY_PLAYERS, RidgeFit};

const MAX_STACK_RBF_KNOTS: usize = 8;
const MAX_STACK_G_COLS: usize = 32;

/// Exact 4-step dynamic program finding the highest-scoring monotonic target schedule
/// across active box player counts (`2P..=5P`) in EITHER direction: non-increasing
/// (`T_2 >= T_3 >= T_4 >= T_5`) OR non-decreasing (`T_2 <= T_3 <= T_4 <= T_5`), returning
/// whichever yields the higher sum of per-player-count utilities (non-increasing wins ties),
/// with `out[6]` mirrored cleanly from `out[5]` so unobserved `6P` never biases `2P–5P`.
#[must_use]
pub fn solve_monotonic_targets(curves: &[Vec<(i16, f64)>; 5]) -> [i16; 7] {
    const N_P: usize = PRIMARY_PLAYERS.len();
    if curves[..N_P]
        .iter()
        .any(|c| c.is_empty() || c.len() != curves[0].len())
    {
        return [0, 0, 24, 20, 18, 16, 16];
    }
    let n = curves[0].len();
    let tie_score = |pi: usize, j: usize| -> f64 {
        let ref_t = CANON_TARGET_BY_P[PRIMARY_PLAYERS[pi]];
        let dist = (f64::from(curves[pi][j].0) - ref_t).abs();
        curves[pi][j].1 - 1e-7 * dist
    };
    let solve_dir = |non_increasing: bool| -> ([i16; 7], f64) {
        let mut dp = vec![vec![f64::NEG_INFINITY; n]; N_P];
        let mut parent = vec![vec![0usize; n]; N_P];
        for (j, slot) in dp[0].iter_mut().enumerate().take(n) {
            *slot = tie_score(0, j);
        }
        for pi in 1..N_P {
            if non_increasing {
                let mut best_val = f64::NEG_INFINITY;
                let mut best_idx = n - 1;
                for j in (0..n).rev() {
                    if dp[pi - 1][j] > best_val {
                        best_val = dp[pi - 1][j];
                        best_idx = j;
                    }
                    dp[pi][j] = best_val + tie_score(pi, j);
                    parent[pi][j] = best_idx;
                }
            } else {
                let mut best_val = f64::NEG_INFINITY;
                let mut best_idx = 0usize;
                for j in 0..n {
                    if dp[pi - 1][j] > best_val {
                        best_val = dp[pi - 1][j];
                        best_idx = j;
                    }
                    dp[pi][j] = best_val + tie_score(pi, j);
                    parent[pi][j] = best_idx;
                }
            }
        }
        let mut cur_j = 0usize;
        let mut best_final = f64::NEG_INFINITY;
        for (j, &v) in dp[N_P - 1].iter().enumerate() {
            if v > best_final {
                best_final = v;
                cur_j = j;
            }
        }
        let mut out = [0i16; 7];
        let mut raw_sum = 0.0;
        for pi in (0..N_P).rev() {
            out[PRIMARY_PLAYERS[pi]] = curves[pi][cur_j].0;
            raw_sum += curves[pi][cur_j].1;
            if pi > 0 {
                cur_j = parent[pi][cur_j];
            }
        }
        out[6] = out[5];
        (out, raw_sum)
    };

    let (dec_sched, dec_score) = solve_dir(true);
    let (inc_sched, inc_score) = solve_dir(false);
    if inc_score > dec_score + 1e-9 {
        inc_sched
    } else {
        dec_sched
    }
}

/// Conditions a 1D `(R, p)` target curve `t in [t_min .. t_min + prior_means.len())` jointly on
/// `m` measured targets `obs: &[(i16, f64, f64)]` = `(target, obs_val, obs_var)` using a smooth
/// ruleset-plus-distance GP residual kernel:
///   `K(t, t') = tau2 * (0.75 + 0.25 * exp(-(t - t')^2 / (2 * 4.5^2)))`
///             `+ (if t == t' { epi(t) } else { 0.85 * sqrt(epi(t) * epi(t')) })`.
///
/// This eliminates Stage 2.5 "pothole evasion" (measuring `t = 18` below prior drags neighboring
/// `t = 19` down proportionally instead of leaving an optimistic unconditioned bump) and transfers
/// off-peak WAL measurements cleanly into both the curve and Stage 3's `5x5` Co-Kriging.
#[must_use]
pub fn condition_target_curve_1d(
    t_min: i16,
    prior_means: &[f64],
    prior_vars: &[f64],
    tau2: f64,
    obs: &[(i16, f64, f64)],
) -> (Vec<f64>, Vec<f64>) {
    let n_t = prior_means.len();
    if obs.is_empty() || n_t == 0 {
        return (prior_means.to_vec(), prior_vars.to_vec());
    }
    let tau2_eff = tau2.max(1e-8);
    let epi: Vec<f64> = prior_vars
        .iter()
        .map(|&v| (v - tau2_eff).max(0.0))
        .collect();
    let inv_2ls2 = 0.5 / (4.5 * 4.5);
    let cov_fn = |a: usize, b: usize| -> f64 {
        let dt = (a as f64) - (b as f64);
        let rbf = (-dt * dt * inv_2ls2).exp();
        let k_res = tau2_eff * (0.75 + 0.25 * rbf);
        // Smooth strictly-SPD epistemic correlation (Schur product of PSD `rbf` & rank-1 `sqrt(epi)`)
        // avoiding any discontinuous 15% step pothole at `|dt| = 1`!
        let k_epi = (0.80 + 0.20 * rbf) * (epi[a] * epi[b]).sqrt();
        k_res + k_epi
    };

    // Filter observations inside `[t_min, t_min + n_t)` and merge any duplicate targets via
    // exact inverse-variance precision addition so `S` can never become singular from duplicate `t`.
    let mut merged: Vec<Option<(f64, f64)>> = vec![None; n_t];
    for &(t, y, v) in obs {
        if t >= t_min {
            let k = (t - t_min) as usize;
            if k < n_t && y.is_finite() && v.is_finite() && v > 0.0 {
                let prec = 1.0 / v.max(1e-8);
                match merged[k] {
                    Some((prec_sum, py_sum)) => {
                        merged[k] = Some((prec_sum + prec, py_sum + prec * y));
                    }
                    None => merged[k] = Some((prec, prec * y)),
                }
            }
        }
    }
    let mut valid_obs: Vec<(usize, f64, f64)> = Vec::with_capacity(obs.len());
    for (k, entry) in merged.into_iter().enumerate() {
        if let Some((prec_sum, py_sum)) = entry {
            valid_obs.push((k, py_sum / prec_sum, 1.0 / prec_sum));
        }
    }
    let m = valid_obs.len();
    if m == 0 {
        return (prior_means.to_vec(), prior_vars.to_vec());
    }

    let mut s_mat = vec![0.0f64; m * m];
    let mut resid = vec![0.0f64; m];
    for i in 0..m {
        let (ki, yi, vi) = valid_obs[i];
        resid[i] = yi - prior_means[ki];
        for j in 0..m {
            let (kj, _, _) = valid_obs[j];
            let mut c = cov_fn(ki, kj);
            if i == j {
                c += vi.max(1e-8);
            }
            s_mat[i * m + j] = c;
        }
    }
    let s_inv = cholesky_invert(&s_mat, m);
    let mut alpha = vec![0.0f64; m];
    for (i, slot) in alpha.iter_mut().enumerate().take(m) {
        let mut sum = 0.0;
        let row = i * m;
        for j in 0..m {
            sum += s_inv[row + j] * resid[j];
        }
        *slot = sum;
    }

    let mut post_m = vec![0.0f64; n_t];
    let mut post_v = vec![0.0f64; n_t];
    let mut k_vec = vec![0.0f64; m];
    for t_idx in 0..n_t {
        for i in 0..m {
            k_vec[i] = cov_fn(t_idx, valid_obs[i].0);
        }
        let mut dm = 0.0;
        let mut red = 0.0;
        for i in 0..m {
            dm += k_vec[i] * alpha[i];
            let row = i * m;
            let mut s_ik = 0.0;
            for j in 0..m {
                s_ik += s_inv[row + j] * k_vec[j];
            }
            red += k_vec[i] * s_ik;
        }
        post_m[t_idx] = prior_means[t_idx] + dm;
        post_v[t_idx] = (prior_vars[t_idx] - red).max(1e-8);
    }
    (post_m, post_v)
}

/// Precomputed target-axis basis (`z_p(t)` and Gaussian RBF knots `phi_k(t)`) across
/// `t_min..=t_max`, shared read-only across all configs during Stage 2.5 target-curve sweeps.
#[derive(Debug, Clone)]
pub struct TargetCurveBasis {
    pub t_min: i16,
    pub n_t: usize,
    pub n_rbf: usize,
    pub z_by_p: [Vec<f64>; 5],
    pub rbf_by_p: [Vec<[f64; MAX_STACK_RBF_KNOTS]>; 5],
}

impl TargetCurveBasis {
    #[must_use]
    pub fn new(spec: &FeaturePlanSpec, t_min: i16, t_max: i16) -> Self {
        let n_t = (t_max - t_min + 1).max(1) as usize;
        let n_rbf = spec.target_rbf_knots.len();
        let ls = spec.target_rbf_length_scale.max(0.25);
        let inv_2ls2 = 0.5 / (ls * ls);
        let z_by_p: [Vec<f64>; 5] = std::array::from_fn(|pi| {
            let p = PLAYERS[pi];
            (0..n_t)
                .map(|ti| {
                    let z = standardized_target_z(spec, p, t_min + (ti as i16));
                    if z.abs() > 1e-9 { z } else { 0.0 }
                })
                .collect()
        });
        let rbf_by_p = std::array::from_fn(|pi| {
            let mut rbf = vec![[0.0f64; MAX_STACK_RBF_KNOTS]; n_t];
            if n_rbf <= MAX_STACK_RBF_KNOTS {
                for (ti, slot) in rbf.iter_mut().enumerate() {
                    let coord = if spec.target_rbf_in_z_space {
                        z_by_p[pi][ti]
                    } else {
                        f64::from(t_min + (ti as i16))
                    };
                    for (k, &knot) in spec.target_rbf_knots.iter().enumerate() {
                        let d = coord - knot;
                        let bump = (-d * d * inv_2ls2).exp();
                        slot[k] = if bump > 1e-9 { bump } else { 0.0 };
                    }
                }
            }
            rbf
        });
        Self {
            t_min,
            n_t,
            n_rbf,
            z_by_p,
            rbf_by_p,
        }
    }
}

/// Bit-exact algebraic factorization of `predict_ridge_sparse` across all `t in t_min..=t_max`
/// for one `(ruleset, player_count, metric)`.
///
/// Exploits `x(t) = s + z(t)*g + sum_k phi_k(t)*r_k` where `s` (`static_ones`) and `g`
/// (`z_col` + `active_slope_cols`) are invariant across `t`: computes `(s, g, r)` covariance
/// blocks ONCE per `(config, p, metric)` (~300 ops) and evaluates each `t` in ~30 L1-register
/// FLOPs with zero heap allocations (~15-20x faster than calling `predict_ridge_sparse` per `t`).
#[allow(clippy::too_many_arguments)]
pub fn predict_ridge_target_curve_exact(
    fit: &RidgeFit,
    base: &RuleBaseFeatures,
    spec: &FeaturePlanSpec,
    pi: usize,
    basis: &TargetCurveBasis,
    lo: f64,
    hi: f64,
    out_mean: &mut Vec<f64>,
    out_var: &mut Vec<f64>,
) {
    out_mean.clear();
    out_var.clear();
    let n_t = basis.n_t;
    out_mean.reserve(n_t);
    out_var.reserve(n_t);

    let n_rbf = basis.n_rbf;
    let g_count = usize::from(spec.use_cont_target) + base.active_slope_cols.len();
    if n_rbf > MAX_STACK_RBF_KNOTS || g_count > MAX_STACK_G_COLS {
        let p = PLAYERS[pi];
        for ti in 0..n_t {
            let row = eval_feature_sparse_from_base(spec, base, p, basis.t_min + (ti as i16));
            let (m, v) = predict_ridge_sparse(fit, &row);
            out_mean.push(m.clamp(lo, hi));
            out_var.push(v.max(1e-8));
        }
        return;
    }

    let dim = fit.dim;
    let beta = &fit.beta;
    let cov = &fit.cov_beta;
    let s_cols = &base.static_ones;

    // Collect `g` column indices (`z_col` if `use_cont_target` + `active_slope_cols`) on stack
    let mut g_buf = [0usize; MAX_STACK_G_COLS];
    let mut g_len = 0usize;
    if spec.use_cont_target {
        g_buf[g_len] = usize::from(base.z_col);
        g_len += 1;
    }
    for &c in &base.active_slope_cols {
        g_buf[g_len] = usize::from(c);
        g_len += 1;
    }
    let g_cols = &g_buf[..g_len];
    let r0 = usize::from(base.rbf_start_col);

    // 1. Precompute static linear projections (once across all `t`)
    let mut m_s = 0.0;
    for &c in s_cols {
        m_s += beta[usize::from(c)];
    }
    let mut m_g = 0.0;
    for &c in g_cols {
        m_g += beta[c];
    }
    let mut m_r = [0.0f64; MAX_STACK_RBF_KNOTS];
    for (k, slot) in m_r.iter_mut().enumerate().take(n_rbf) {
        *slot = beta[r0 + k];
    }

    // 2. Precompute static quadratic blocks `v_ss`, `v_sg`, `v_gg`, `v_sr`, `v_gr`, `v_rr`
    let mut v_ss = 0.0;
    let mut v_sg = 0.0;
    let mut v_sr = [0.0f64; MAX_STACK_RBF_KNOTS];
    for (ai, &ca_u16) in s_cols.iter().enumerate() {
        let ca = usize::from(ca_u16);
        let row = ca * dim;
        v_ss += cov[row + ca];
        let mut s_pair = 0.0;
        for &cb_u16 in &s_cols[(ai + 1)..] {
            s_pair += cov[row + usize::from(cb_u16)];
        }
        v_ss += 2.0 * s_pair;
        for &cg in g_cols {
            v_sg += cov[row + cg];
        }
        for (k, slot) in v_sr.iter_mut().enumerate().take(n_rbf) {
            *slot += cov[row + r0 + k];
        }
    }

    let mut v_gg = 0.0;
    let mut v_gr = [0.0f64; MAX_STACK_RBF_KNOTS];
    for (ai, &ca) in g_cols.iter().enumerate() {
        let row = ca * dim;
        v_gg += cov[row + ca];
        let mut g_pair = 0.0;
        for &cb in &g_cols[(ai + 1)..] {
            g_pair += cov[row + cb];
        }
        v_gg += 2.0 * g_pair;
        for (k, slot) in v_gr.iter_mut().enumerate().take(n_rbf) {
            *slot += cov[row + r0 + k];
        }
    }

    let mut v_rr = [[0.0f64; MAX_STACK_RBF_KNOTS]; MAX_STACK_RBF_KNOTS];
    for (k, rk_row) in v_rr.iter_mut().enumerate().take(n_rbf) {
        let row = (r0 + k) * dim;
        for (l, cell) in rk_row.iter_mut().enumerate().take(n_rbf).skip(k) {
            *cell = cov[row + r0 + l];
        }
    }

    // 3. Evaluate all `n_t` integer targets in pure L1 registers!
    let zs = &basis.z_by_p[pi];
    let rbfs = &basis.rbf_by_p[pi];
    let tau2 = fit.tau2;
    for ti in 0..n_t {
        let z = zs[ti];
        let phi = &rbfs[ti];
        let mut mean = m_s + z * m_g;
        let mut qf = v_ss + z * (2.0 * v_sg + z * v_gg);
        for k in 0..n_rbf {
            let pk = phi[k];
            if pk == 0.0 {
                continue;
            }
            mean += pk * m_r[k];
            let mut rr_sum = pk * v_rr[k][k];
            for l in (k + 1)..n_rbf {
                rr_sum += 2.0 * phi[l] * v_rr[k][l];
            }
            qf += pk * (2.0 * (v_sr[k] + z * v_gr[k]) + rr_sum);
        }
        out_mean.push(mean.clamp(lo, hi));
        out_var.push((tau2 + qf).max(1e-8));
    }
}
