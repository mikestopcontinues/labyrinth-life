//! Stage-matched Solo D-optimal and uniform random baseline controls.

use anyhow::Result;
use lablife_lab::surrogate::{
    Mulberry32, MultiModeCellId, MultiModeFactorSpace, MultiModeSurrogate, SparseRow,
    quad_form_sparse, sherman_morrison_update,
};
use std::collections::HashSet;

#[allow(clippy::too_many_arguments)]
pub fn select_dopt_stage_a(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    eligible: &[MultiModeCellId],
    budget: usize,
    min_per_mode: usize,
) -> Result<Vec<MultiModeCellId>> {
    let sb = surrogate.score_base_fit();
    let (typ_scr_s, _) = surrogate.typical_screen_se();
    let dim = sb.dim;
    let rows: Vec<SparseRow> = eligible
        .iter()
        .map(|&c| space.encode_cell(c))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut cov = sb.cov_beta.clone();
    let noise_var = (sb.tau2 + typ_scr_s * typ_scr_s).max(1e-4);
    let mut picked = vec![false; eligible.len()];
    let mut counts = vec![0usize; space.mode_count()];
    let mut out = Vec::with_capacity(budget.min(eligible.len()));
    for _ in 0..budget.min(eligible.len()) {
        let mut avail = vec![0usize; space.mode_count()];
        for (i, c) in eligible.iter().enumerate() {
            if !picked[i] {
                avail[c.mode_idx] += 1;
            }
        }
        let mut def = 0usize;
        let mut need = vec![false; space.mode_count()];
        for m in 0..space.mode_count() {
            let n = min_per_mode.saturating_sub(counts[m]).min(avail[m]);
            if n > 0 {
                def += n;
                need[m] = true;
            }
        }
        let enforce = def > 0 && def >= budget.saturating_sub(out.len());
        let mut best: Option<(f64, usize)> = None;
        for (i, row) in rows.iter().enumerate() {
            if picked[i] || (enforce && !need[eligible[i].mode_idx]) {
                continue;
            }
            let lev = quad_form_sparse(&cov, row, dim);
            if best.is_none_or(|b| lev > b.0) {
                best = Some((lev, i));
            }
        }
        let Some((_, idx)) = best else {
            break;
        };
        picked[idx] = true;
        counts[eligible[idx].mode_idx] += 1;
        out.push(eligible[idx]);
        sherman_morrison_update(&mut cov, &rows[idx], dim, noise_var);
    }
    Ok(out)
}

#[must_use]
pub fn select_dopt_stage_b(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    eligible: &[MultiModeCellId],
    budget: usize,
    min_pairs_per_mode: usize,
    pair_counts: &[usize],
) -> Vec<MultiModeCellId> {
    let mode_count = space.mode_count();
    let d = 1 + mode_count;
    // M5: use the exact `(1+M)x(1+M)` joint hierarchical discrepancy covariance and observed SEs.
    let (_, mut cov, sd_floor) = surrogate.delta_joint_posterior(false, mode_count);
    let (typ_scr_s, _) = surrogate.typical_screen_se();
    let (typ_hi_s, _) = surrogate.typical_high_se();
    let pair_obs_var =
        (typ_scr_s * typ_scr_s + typ_hi_s * typ_hi_s + sd_floor * sd_floor).max(1e-4);
    let mut picked = vec![false; eligible.len()];
    let mut counts = pair_counts.to_vec();
    let mut out = Vec::with_capacity(budget.min(eligible.len()));
    for _ in 0..budget.min(eligible.len()) {
        let mut avail = vec![0usize; mode_count];
        for (i, c) in eligible.iter().enumerate() {
            if !picked[i] {
                avail[c.mode_idx] += 1;
            }
        }
        let mut def = 0usize;
        let mut need = vec![false; mode_count];
        for m in 0..mode_count {
            let n = min_pairs_per_mode.saturating_sub(counts[m]).min(avail[m]);
            if n > 0 {
                def += n;
                need[m] = true;
            }
        }
        let enforce = def > 0 && def >= budget.saturating_sub(out.len());
        let mut best: Option<(f64, usize)> = None;
        for (i, c) in eligible.iter().enumerate() {
            if picked[i] || (enforce && !need[c.mode_idx]) {
                continue;
            }
            let r = SparseRow {
                idx: vec![0u16, (1 + c.mode_idx) as u16],
                val: vec![1.0, 1.0],
            };
            let lev = quad_form_sparse(&cov, &r, d);
            if best.is_none_or(|b| lev > b.0) {
                best = Some((lev, i));
            }
        }
        let Some((_, idx)) = best else {
            break;
        };
        picked[idx] = true;
        counts[eligible[idx].mode_idx] += 1;
        out.push(eligible[idx]);
        let r = SparseRow {
            idx: vec![0u16, (1 + eligible[idx].mode_idx) as u16],
            val: vec![1.0, 1.0],
        };
        sherman_morrison_update(&mut cov, &r, d, pair_obs_var);
    }
    out
}

#[must_use]
pub fn select_random_cells(
    eligible: &[MultiModeCellId],
    budget: usize,
    min_per_mode: usize,
    init_counts: &[usize],
    seed: u64,
) -> Vec<MultiModeCellId> {
    let mut rng = Mulberry32::new((seed as u32).max(1));
    let mut order: Vec<usize> = (0..eligible.len()).collect();
    for i in (1..order.len()).rev() {
        let j = (rng.next_f64() * ((i + 1) as f64)).floor() as usize;
        order.swap(i, j.min(i));
    }
    let mut counts = init_counts.to_vec();
    let mut picked = HashSet::new();
    let mut out = Vec::with_capacity(budget.min(eligible.len()));
    for &idx in &order {
        if out.len() >= budget {
            break;
        }
        let c = eligible[idx];
        if counts[c.mode_idx] < min_per_mode && picked.insert(idx) {
            counts[c.mode_idx] += 1;
            out.push(c);
        }
    }
    for &idx in &order {
        if out.len() >= budget {
            break;
        }
        if picked.insert(idx) {
            out.push(eligible[idx]);
        }
    }
    out
}
