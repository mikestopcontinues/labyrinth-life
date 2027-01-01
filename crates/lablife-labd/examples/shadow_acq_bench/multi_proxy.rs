//! Production-faithful Multi comparator mirroring `crates/lablife-train/src/bayes_explorer/`
//! (`snapshot_bgg.rs`, `snapshot_plan.rs`, `batch_builder.rs`, `types.rs`), v3 simplified proxy
//! reference, shared exact-`Δw` D-optimal budget filler, and H5 KB parity self-check.

use crate::multi_data::{
    ArmState, BASE_NOISE_AI, BASE_NOISE_BGG, BASE_NOISE_GATE, DEPTH_LADDER, MultiArmSpec,
    MultiShadowAdapter, PRODUCTION_COST_FACTOR, incremental_precision,
};
use anyhow::{Result, ensure};
use lablife_lab::surrogate::{
    AcqDiagnostics, JointActionDraw, Mulberry32, PosteriorAdapter, RidgeFit, StreamRng, TOP_K_KITS,
    cholesky_invert, quad_form_sparse, quantile, sherman_morrison_update,
};

const PROD_DRAWS: usize = 64;
const PROD_FRONTIER_ALPHA: f64 = 0.75;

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

/// Fills remaining batch budget greedily via exact-`Δw` Sherman-Morrison D-optimal selection.
#[allow(clippy::too_many_arguments)]
pub fn fill_dopt_budget(
    arms: &[MultiArmSpec],
    states: &[ArmState],
    tau2: f64,
    dim: usize,
    cov_d: &mut [f64],
    seen: &mut [bool],
    chosen: &mut Vec<usize>,
    spent: &mut f64,
    batch_cost_budget: f64,
) {
    let sig2 = BASE_NOISE_AI * BASE_NOISE_AI;
    while *spent < batch_cost_budget {
        let mut best: Option<(f64, usize, f64, usize)> = None;
        for (i, (arm, st)) in arms.iter().zip(states).enumerate() {
            if seen[i] {
                continue;
            }
            let Some(dn) = st.next_delta_games() else {
                continue;
            };
            let cost = (dn as f64) * arm.cost_mult;
            if *spent + cost > batch_cost_budget + 1e-9 {
                continue;
            }
            let dw = incremental_precision(st.n_games, st.n_games + dn, tau2, sig2);
            let qf = quad_form_sparse(cov_d, &arm.row, dim);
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
        *spent += cost;
        let dw = incremental_precision(states[idx].n_games, states[idx].n_games + dn, tau2, sig2);
        if dw > 1e-12 {
            sherman_morrison_update(cov_d, &arms[idx].row, dim, 1.0 / dw);
        }
    }
}

/// Production-faithful Multi comparator mirroring `bayes_explorer`:
/// - `S=64` correlated blended-score posterior draws `j = 0.55*ai + 0.45*((bgg-3)*20)`
///   (`snapshot_bgg.rs:248-316`)
/// - Per-board `lcb_star`, `2.0 * p_pareto * j_sd + 1.5 * p_top_k * j_sd` (`snapshot_plan.rs:183-186`)
/// - Player-count cost divisor `PRODUCTION_COST_FACTOR[p]` (`1.0..=1.45`, `types.rs:17`) — NO raw
///   next-step game count in the denominator
/// - Exact-mode single exponential race with `frontier_alpha = 0.75` (`batch_builder.rs:212-238`)
#[allow(clippy::too_many_arguments)]
pub fn pick_prod_faithful_multi(
    arms: &[MultiArmSpec],
    states: &[ArmState],
    f_ai: &RidgeFit,
    f_bgg: &RidgeFit,
    f_gate: &RidgeFit,
    rho_ab: f64,
    rho_ag: f64,
    batch_cost_budget: f64,
    seed: u64,
    diag: &mut AcqDiagnostics,
) -> Result<Vec<usize>> {
    let n = arms.len();
    let adapter = MultiShadowAdapter::try_new(
        arms, states, f_ai, f_bgg, f_gate, rho_ab, rho_ag, true, diag,
    )?;
    let mut rng_s = StreamRng::from_seed_tag(seed, 0x51a7);
    let mut buf = vec![JointActionDraw::default(); n];
    let mut ai_draws = vec![vec![0.0_f64; PROD_DRAWS]; n];
    let mut bgg_draws = vec![vec![0.0_f64; PROD_DRAWS]; n];
    let mut j_draws = vec![vec![0.0_f64; PROD_DRAWS]; n];
    let mut ok_hits = vec![0usize; n];
    let mut pareto_hits = vec![0usize; n];
    let mut top_k_hits = vec![0usize; n];

    let max_board = arms.iter().map(|a| a.board_group).max().unwrap_or(0);
    let board_count = max_board + 1;
    let mut draw_ranks: Vec<(usize, f64, f64, f64)> = Vec::new();
    for s in 0..PROD_DRAWS {
        adapter.draw_joint_landscape(1.0, &mut rng_s, diag, &mut buf);
        for (i, d) in buf.iter().enumerate() {
            if !d.obj0.is_finite() || !d.obj1.is_finite() {
                diag.nonfinite_draws += 1;
                continue;
            }
            let bgg = d.obj1.clamp(3.0, 9.5);
            let bgg_norm = ((bgg - 3.0) * 20.0).clamp(0.0, 100.0);
            let j = 0.55 * d.obj0 + 0.45 * bgg_norm;
            ai_draws[i][s] = d.obj0;
            bgg_draws[i][s] = bgg;
            j_draws[i][s] = j;
            if d.feasible {
                ok_hits[i] += 1;
            }
        }
        for bd in 0..board_count {
            draw_ranks.clear();
            for (i, arm) in arms.iter().enumerate() {
                if arm.board_group == bd && buf[i].feasible {
                    draw_ranks.push((i, j_draws[i][s], ai_draws[i][s], bgg_draws[i][s]));
                }
            }
            draw_ranks.sort_by(|a, b| b.1.total_cmp(&a.1));
            for item in draw_ranks.iter().take(TOP_K_KITS) {
                top_k_hits[item.0] += 1;
            }
            draw_ranks.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| b.3.total_cmp(&a.3)));
            let mut max_bgg = f64::NEG_INFINITY;
            for item in &draw_ranks {
                if item.3 > max_bgg {
                    pareto_hits[item.0] += 1;
                    max_bgg = item.3;
                }
            }
        }
    }

    let sf = PROD_DRAWS as f64;
    let sf_m1 = (PROD_DRAWS - 1) as f64;
    let mut j_sd = vec![0.0; n];
    let mut j_ci90 = vec![[0.0; 2]; n];
    let mut j_ci95 = vec![[0.0; 2]; n];
    let mut ai_sd = vec![0.0; n];
    let mut p_ok = vec![0.0; n];
    for i in 0..n {
        let mut js = std::mem::take(&mut j_draws[i]);
        let mut ais = std::mem::take(&mut ai_draws[i]);
        js.sort_by(f64::total_cmp);
        ais.sort_by(f64::total_cmp);
        let jm = js.iter().sum::<f64>() / sf;
        j_sd[i] = (js.iter().map(|&x| (x - jm).powi(2)).sum::<f64>() / sf_m1).sqrt();
        j_ci90[i] = [quantile(&js, 0.05), quantile(&js, 0.95)];
        j_ci95[i] = [quantile(&js, 0.025), quantile(&js, 0.975)];
        let am = ais.iter().sum::<f64>() / sf;
        ai_sd[i] = (ais.iter().map(|&x| (x - am).powi(2)).sum::<f64>() / sf_m1).sqrt();
        p_ok[i] = (ok_hits[i] as f64) / sf;
    }

    let mut lcb_star = vec![f64::NEG_INFINITY; board_count];
    for i in 0..n {
        let bd = arms[i].board_group;
        if p_ok[i] >= 0.8 && states[i].n_games > 0 && j_ci95[i][0] > lcb_star[bd] {
            lcb_star[bd] = j_ci95[i][0];
        }
    }
    for (bd, slot) in lcb_star.iter_mut().enumerate() {
        if !slot.is_finite() {
            let best_l = (0..n)
                .filter(|&i| arms[i].board_group == bd)
                .map(|i| j_ci90[i][0])
                .fold(f64::NEG_INFINITY, f64::max);
            *slot = if best_l.is_finite() { best_l } else { 70.0 };
        }
    }

    let mut board_arm_cnt = vec![0usize; board_count];
    let mut sum_f = vec![0.0; board_count];
    let mut sum_e = vec![0.0; board_count];
    let mut cands: Vec<(usize, usize, f64, f64, f64)> = Vec::new();
    for (i, (arm, st)) in arms.iter().zip(states).enumerate() {
        board_arm_cnt[arm.board_group] += 1;
        let Some(dn) = st.next_delta_games() else {
            continue;
        };
        let bd = arm.board_group;
        let pp = (pareto_hits[i] as f64) / sf;
        let pk = (top_k_hits[i] as f64) / sf;
        let cfg_front = p_ok[i]
            * ((j_ci95[i][1] - lcb_star[bd] + 0.9).max(0.0)
                + 2.0 * pp * j_sd[i]
                + 1.5 * pk * j_sd[i]);
        let se_cost = ai_sd[i].max(0.15) / PRODUCTION_COST_FACTOR[arm.players];
        let w_front = cfg_front * se_cost;
        let depth_decay = 1.0 / (1.0 + (st.n_games as f64) / 12.0).powf(1.25);
        let w_equal = depth_decay * se_cost * (0.25 + 0.75 * p_ok[i]);
        sum_f[bd] += w_front;
        sum_e[bd] += w_equal;
        cands.push((i, bd, w_front, w_equal, (dn as f64) * arm.cost_mult));
    }

    let mut rng = Mulberry32::new(0x51a7_beef_u32 ^ ((seed as u32).wrapping_mul(1_597_334_677)));
    let alpha = PROD_FRONTIER_ALPHA;
    let total_n = n.max(1) as f64;
    let mut keyed: Vec<(usize, f64, f64)> = cands
        .into_iter()
        .filter_map(|(i, bd, wf, we, cost)| {
            let bw = (board_arm_cnt[bd] as f64) / total_n;
            let fn_w = if sum_f[bd] > 0.0 { wf / sum_f[bd] } else { 0.0 };
            let en_w = if sum_e[bd] > 0.0 { we / sum_e[bd] } else { 0.0 };
            let w = bw * (alpha * fn_w + (1.0 - alpha) * en_w);
            (w > 0.0).then(|| (i, rng.next_f64().max(1e-12).ln() / w.max(1e-12), cost))
        })
        .collect();
    keyed.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut chosen = Vec::new();
    let mut spent = 0.0;
    for (i, _, cost) in keyed {
        if spent + cost > batch_cost_budget + 1e-9 {
            continue;
        }
        chosen.push(i);
        spent += cost;
    }
    Ok(chosen)
}

/// Legacy v3 simplified Multi proxy (retained solely to measure drift from v3 -> v4).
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
    fill_dopt_budget(
        arms,
        states,
        f_ai.tau2,
        dim,
        &mut cov_d,
        &mut seen,
        &mut chosen,
        &mut spent,
        batch_cost_budget,
    );
    chosen
}
