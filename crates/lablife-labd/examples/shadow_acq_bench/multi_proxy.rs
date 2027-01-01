//! Simplified Multi exp-race + exact-Δw D-optimal proxy selector and H5 repeat-measurement
//! covariance parity self-check.

use crate::multi_data::{
    ArmState, BASE_NOISE_AI, BASE_NOISE_BGG, BASE_NOISE_GATE, DEPTH_LADDER, MultiArmSpec,
    incremental_precision,
};
use anyhow::{Result, ensure};
use lablife_lab::surrogate::{
    Mulberry32, RidgeFit, cholesky_invert, quad_form_sparse, sherman_morrison_update,
};

/// Independent self-check verifying H5 exact incremental-precision KB covariance parity against
/// a cumulative precision matrix rebuilt from scratch (`prior + w(target) * x x^T`) across every
/// depth transition (`0 -> 3 -> 12 -> 24 -> 48 -> 96`).
pub fn verify_repeat_measurement_kb_parity(arms: &[MultiArmSpec], dim: usize) -> Result<()> {
    let tau2 = 2.5;
    let sig2 = BASE_NOISE_AI * BASE_NOISE_AI;
    let mut prior = vec![0.0; dim * dim];
    for i in 0..dim {
        prior[i * dim + i] = if i == 0 { 1e-4 } else { 0.25 };
    }
    let mut cov_kb = cholesky_invert(&prior, dim);
    let arm = &arms[0];
    let mut n_cur = 0usize;
    for &target in &DEPTH_LADDER {
        let dw = incremental_precision(n_cur, target, tau2, sig2);
        sherman_morrison_update(&mut cov_kb, &arm.row, dim, 1.0 / dw);
        // Independently rebuild exact reference precision from total observation count `target`.
        let w_cum = 1.0 / (tau2 + sig2 / (target as f64));
        let mut prec_ref = prior.clone();
        for (&ia, &va) in arm.row.idx.iter().zip(&arm.row.val) {
            for (&ib, &vb) in arm.row.idx.iter().zip(&arm.row.val) {
                prec_ref[usize::from(ia) * dim + usize::from(ib)] += w_cum * va * vb;
            }
        }
        let cov_exact = cholesky_invert(&prec_ref, dim);
        let max_err = cov_kb
            .iter()
            .zip(&cov_exact)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f64, f64::max);
        ensure!(
            max_err < 1e-7,
            "H5 KB covariance parity failed at {n_cur}->{target} (max_err={max_err:.2e})"
        );
        n_cur = target;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn pick_simplified_proxy(
    arms: &[MultiArmSpec],
    states: &[ArmState],
    f_ai: &RidgeFit,
    f_bgg: &RidgeFit,
    f_gate: &RidgeFit,
    dim: usize,
    batch_cost_budget: f64,
    rng: &mut Mulberry32,
) -> Vec<usize> {
    let mut lcb_star = f64::NEG_INFINITY;
    let mut cands = Vec::new();
    for (i, (arm, st)) in arms.iter().zip(states).enumerate() {
        let Some(dn) = st.next_delta_games() else {
            continue;
        };
        let mut ra = 0.0;
        let mut rb = 0.0;
        let mut rg = 0.0;
        for (&c, &w) in arm.row.idx.iter().zip(&arm.row.val) {
            let ci = usize::from(c);
            ra += w * f_ai.beta[ci];
            rb += w * f_bgg.beta[ci];
            rg += w * f_gate.beta[ci];
        }
        let qf_a = quad_form_sparse(&f_ai.cov_beta, &arm.row, dim);
        let nf = st.n_games.max(1) as f64;
        let (ma, sd_a, mb, p_ok) = if st.n_games > 0 {
            let ka = f_ai.tau2 / (f_ai.tau2 + (BASE_NOISE_AI * BASE_NOISE_AI) / nf);
            let kb = f_bgg.tau2 / (f_bgg.tau2 + (BASE_NOISE_BGG * BASE_NOISE_BGG) / nf);
            let kg = f_gate.tau2 / (f_gate.tau2 + (BASE_NOISE_GATE * BASE_NOISE_GATE) / nf);
            let v_a = (1.0 - ka).powi(2) * qf_a + (1.0 - ka) * f_ai.tau2;
            let g_m = (1.0 - kg) * rg + kg * st.mean_gate;
            (
                (1.0 - ka) * ra + ka * st.mean_ai,
                v_a.max(0.05).sqrt(),
                (1.0 - kb) * rb + kb * st.mean_bgg,
                1.0 / (1.0 + (-g_m * 2.0).exp()),
            )
        } else {
            (
                ra,
                (qf_a + f_ai.tau2).sqrt(),
                rb,
                1.0 / (1.0 + (-rg * 2.0).exp()),
            )
        };
        let j = 0.55 * ma + 0.45 * ((mb - 3.0) * 20.0);
        if st.n_games > 0 && p_ok >= 0.7 {
            lcb_star = lcb_star.max(j - 1.96 * sd_a);
        }
        cands.push((i, j, sd_a, p_ok, (dn as f64) * arm.cost_mult, dn));
    }
    if !lcb_star.is_finite() {
        lcb_star = 70.0;
    }
    let mut f_keyed: Vec<(usize, f64, f64, usize)> = cands
        .iter()
        .filter_map(|&(i, j, sd, p_ok, cost, dn)| {
            let wf = p_ok * (j + 1.96 * sd - lcb_star + 0.9).max(0.0) * (sd / cost.max(1.0));
            (wf > 0.0).then(|| (i, rng.next_f64().max(1e-12).ln() / wf, cost, dn))
        })
        .collect();
    f_keyed.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut chosen = Vec::new();
    let mut seen = vec![false; arms.len()];
    let mut spent = 0.0;
    let mut cov_d = f_ai.cov_beta.clone();
    let front_cap = batch_cost_budget * 0.80;
    let sig2 = BASE_NOISE_AI * BASE_NOISE_AI;
    for (i, _, cost, dn) in f_keyed {
        if spent + cost > front_cap + 1e-9 {
            continue;
        }
        seen[i] = true;
        chosen.push(i);
        spent += cost;
        let dw = incremental_precision(states[i].n_games, states[i].n_games + dn, f_ai.tau2, sig2);
        if dw > 1e-12 {
            sherman_morrison_update(&mut cov_d, &arms[i].row, dim, 1.0 / dw);
        }
    }
    while spent < batch_cost_budget {
        let mut best: Option<(f64, usize, f64, usize)> = None;
        for &(i, _, _, _, cost, dn) in &cands {
            if seen[i] || spent + cost > batch_cost_budget + 1e-9 {
                continue;
            }
            let dw =
                incremental_precision(states[i].n_games, states[i].n_games + dn, f_ai.tau2, sig2);
            let qf = quad_form_sparse(&cov_d, &arms[i].row, dim);
            let info_per_cost = (0.5 * (1.0 + dw * qf).ln()) / cost.max(1.0);
            if best.is_none_or(|x| info_per_cost > x.0) {
                best = Some((info_per_cost, i, cost, dn));
            }
        }
        let Some((_, idx, cost, dn)) = best else {
            break;
        };
        seen[idx] = true;
        chosen.push(idx);
        spent += cost;
        let dw = incremental_precision(
            states[idx].n_games,
            states[idx].n_games + dn,
            f_ai.tau2,
            sig2,
        );
        if dw > 1e-12 {
            sherman_morrison_update(&mut cov_d, &arms[idx].row, dim, 1.0 / dw);
        }
    }
    chosen
}
