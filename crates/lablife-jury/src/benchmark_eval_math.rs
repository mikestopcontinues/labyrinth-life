//! Pure math kernels for the committed Rust v4 LOCO benchmark scorer (`benchmark-report`):
//! family-balanced simplex ridge regression, calibrated-MSE inner CV, stratum-aware ranking
//! metrics, and exact `G x G` group-clustered paired bootstrap inference.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_MIN_PAIR_HUMAN_DIFF: f64 = 0.25;
pub const MIKE_WEIGHT: f64 = 0.6;
pub const ALVARO_WEIGHT: f64 = 0.4;

#[must_use]
pub(crate) fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

#[must_use]
pub(crate) fn mean_and_sd(vals: &[f64]) -> (f64, f64) {
    let n = vals.len();
    if n == 0 {
        return (0.0, f64::INFINITY);
    }
    let nf = n as f64;
    let m = vals.iter().sum::<f64>() / nf;
    if n <= 1 {
        return (m, f64::INFINITY);
    }
    let var = vals.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (nf - 1.0);
    let sd = var.sqrt();
    (m, if sd > 1e-9 { sd } else { f64::INFINITY })
}

#[must_use]
pub(crate) fn project_simplex(v: &[f64]) -> Vec<f64> {
    let k = v.len();
    if k == 0 {
        return Vec::new();
    }
    if k == 1 {
        return vec![1.0];
    }
    let mut sorted = v.to_vec();
    sorted.sort_by(|a, b| b.total_cmp(a));
    let mut cssv = 0.0;
    let mut rho = 0usize;
    for (j, &val) in sorted.iter().enumerate() {
        cssv += val;
        if val > (cssv - 1.0) / ((j + 1) as f64) {
            rho = j;
        }
    }
    let theta = (sorted[..=rho].iter().sum::<f64>() - 1.0) / ((rho + 1) as f64);
    v.iter().map(|&x| (x - theta).max(0.0)).collect()
}

/// Solves `min_{w in Delta^K, b} (1/n) ||Z w + b - y||^2 + lambda ||w - prior_u||^2`.
#[must_use]
pub(crate) fn fit_simplex_ridge_with_prior(
    z_rows: &[Vec<f64>],
    ys: &[f64],
    prior_u: &[f64],
    lambda: f64,
) -> Vec<f64> {
    let k = prior_u.len();
    let mut w = prior_u.to_vec();
    let n = z_rows.len();
    if k <= 1 || n < 2 {
        return w;
    }
    let nf = n as f64;
    let y_mean = ys.iter().sum::<f64>() / nf;
    let mut z_mean = vec![0.0; k];
    for row in z_rows {
        for (j, &val) in row.iter().enumerate() {
            z_mean[j] += val;
        }
    }
    for m in &mut z_mean {
        *m /= nf;
    }
    let mut gram = vec![0.0; k * k];
    let mut rhs = vec![0.0; k];
    let mut c = vec![0.0; k];
    for (row, &y) in z_rows.iter().zip(ys.iter()) {
        let yc = y - y_mean;
        for j in 0..k {
            c[j] = row[j] - z_mean[j];
        }
        for i in 0..k {
            rhs[i] += c[i] * yc;
            let base = i * k;
            for j in 0..k {
                gram[base + j] += c[i] * c[j];
            }
        }
    }
    for v in &mut gram {
        *v /= nf;
    }
    for v in &mut rhs {
        *v /= nf;
    }
    let frob = gram.iter().map(|v| v * v).sum::<f64>().sqrt();
    let lip = (2.0 * frob + 2.0 * lambda).max(1e-6);
    let step = 1.0 / lip;
    let mut trial = vec![0.0; k];
    for _ in 0..800 {
        for i in 0..k {
            let base = i * k;
            let gw: f64 = (0..k).map(|j| gram[base + j] * w[j]).sum();
            let grad = 2.0 * (gw - rhs[i]) + 2.0 * lambda * (w[i] - prior_u[i]);
            trial[i] = w[i] - step * grad;
        }
        let next = project_simplex(&trial);
        let diff = w
            .iter()
            .zip(&next)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        w = next;
        if diff < 1e-11 {
            break;
        }
    }
    w
}

#[must_use]
pub(crate) fn fit_monotone_linear_cal(xs: &[f64], ys: &[f64]) -> (f64, f64) {
    let n = xs.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    let nf = n as f64;
    let xm = xs.iter().sum::<f64>() / nf;
    let ym = ys.iter().sum::<f64>() / nf;
    let mut num = 0.0;
    let mut den = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - xm;
        num += dx * (y - ym);
        den += dx * dx;
    }
    let slope = if den > 1e-12 {
        (num / den).max(0.0)
    } else {
        0.0
    };
    (ym - slope * xm, slope)
}

#[must_use]
pub(crate) fn rmse(xs: &[f64], ys: &[f64]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let mse = xs
        .iter()
        .zip(ys.iter())
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        / (xs.len() as f64);
    mse.sqrt()
}

fn average_ranks(vals: &[f64]) -> Vec<f64> {
    let n = vals.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| vals[a].total_cmp(&vals[b]));
    let mut ranks = vec![0.0; n];
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && (vals[order[j]] - vals[order[i]]).abs() <= 1e-12 {
            j += 1;
        }
        let avg = f64::midpoint(i as f64, (j - 1) as f64) + 1.0;
        for &idx in &order[i..j] {
            ranks[idx] = avg;
        }
        i = j;
    }
    ranks
}

#[must_use]
pub(crate) fn pearson_r(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() < 2 {
        return None;
    }
    let nf = xs.len() as f64;
    let xm = xs.iter().sum::<f64>() / nf;
    let ym = ys.iter().sum::<f64>() / nf;
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - xm;
        let dy = y - ym;
        num += dx * dy;
        dx2 += dx * dx;
        dy2 += dy * dy;
    }
    let den = (dx2 * dy2).sqrt();
    (den > 1e-12).then(|| (num / den).clamp(-1.0, 1.0))
}

#[must_use]
pub(crate) fn spearman_rho(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() < 2 {
        return None;
    }
    pearson_r(&average_ranks(xs), &average_ranks(ys))
}

#[must_use]
pub(crate) fn pairwise_concordance(
    human: &[f64],
    pred: &[f64],
    min_diff: f64,
) -> (usize, usize, Option<f64>) {
    let mut wins = 0usize;
    let mut total = 0usize;
    for i in 0..human.len() {
        for j in (i + 1)..human.len() {
            let dh = human[i] - human[j];
            let dp = pred[i] - pred[j];
            if dh.abs() < min_diff || dp.abs() <= 1e-12 {
                continue;
            }
            total += 1;
            if dh * dp > 0.0 {
                wins += 1;
            }
        }
    }
    let pct = (total > 0).then_some((wins as f64) * 100.0 / (total as f64));
    (wins, total, pct)
}

#[must_use]
pub(crate) fn within_stratum_concordance(
    human: &[f64],
    pred: &[f64],
    strata: &[bool],
) -> (usize, usize, Option<f64>) {
    let mut wins = 0usize;
    let mut total = 0usize;
    for flag in [true, false] {
        let hs: Vec<f64> = human
            .iter()
            .zip(strata)
            .filter(|&(_, &s)| s == flag)
            .map(|(&h, _)| h)
            .collect();
        let ps: Vec<f64> = pred
            .iter()
            .zip(strata)
            .filter(|&(_, &s)| s == flag)
            .map(|(&p, _)| p)
            .collect();
        let (w, t, _) = pairwise_concordance(&hs, &ps, DEFAULT_MIN_PAIR_HUMAN_DIFF);
        wins += w;
        total += t;
    }
    let pct = (total > 0).then_some((wins as f64) * 100.0 / (total as f64));
    (wins, total, pct)
}

fn paired_counts_between(
    idx_a: &[usize],
    idx_b: &[usize],
    same_group: bool,
    same_stratum_only: bool,
    arr: ContrastEvalArrays<'_>,
) -> (i64, i64, i64) {
    let mut aw = 0i64;
    let mut bw = 0i64;
    let mut tot = 0i64;
    for (p, &i) in idx_a.iter().enumerate() {
        let start = if same_group { p + 1 } else { 0 };
        for &j in &idx_b[start..] {
            if same_stratum_only && arr.strata[i] != arr.strata[j] {
                continue;
            }
            let dh = arr.human[i] - arr.human[j];
            let da = arr.a_z[i] - arr.a_z[j];
            let db = arr.b_z[i] - arr.b_z[j];
            if dh.abs() < DEFAULT_MIN_PAIR_HUMAN_DIFF || da.abs() <= 1e-12 || db.abs() <= 1e-12 {
                continue;
            }
            tot += 1;
            if dh * da > 0.0 {
                aw += 1;
            }
            if dh * db > 0.0 {
                bw += 1;
            }
        }
    }
    (aw, bw, tot)
}

#[derive(Debug, Clone, Copy)]
struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        if bound == 0 { 0 } else { (z as usize) % bound }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricDeltaCi {
    pub delta: f64,
    pub se: Option<f64>,
    pub ci95: Option<[f64; 2]>,
    pub p_two_sided: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedBootstrapContrast {
    pub label: String,
    pub model_a: String,
    pub model_b: String,
    pub n_pairs: i64,
    pub a_wins: i64,
    pub b_wins: i64,
    pub conc: MetricDeltaCi,
    pub within_stratum_conc: MetricDeltaCi,
    pub canon_true_conc: MetricDeltaCi,
    pub canon_false_conc: MetricDeltaCi,
    pub rmse: MetricDeltaCi,
    pub spearman: MetricDeltaCi,
}

fn summarize_dist(mut vals: Vec<f64>, point: f64) -> MetricDeltaCi {
    let n = vals.len();
    if n < 2 {
        return MetricDeltaCi {
            delta: round4(point),
            se: None,
            ci95: None,
            p_two_sided: None,
        };
    }
    let nf = n as f64;
    let m = vals.iter().sum::<f64>() / nf;
    let var = vals.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (nf - 1.0);
    let n_pos = vals.iter().filter(|&&x| x >= 0.0).count() as f64;
    let n_neg = vals.iter().filter(|&&x| x <= 0.0).count() as f64;
    let p2 = (2.0 * ((n_pos + 1.0) / (nf + 1.0)).min((n_neg + 1.0) / (nf + 1.0))).min(1.0);
    vals.sort_by(f64::total_cmp);
    let q = |p: f64| -> f64 {
        let pos = p * ((n - 1) as f64);
        let lo = pos.floor() as usize;
        let hi = pos.ceil() as usize;
        if lo == hi {
            vals[lo]
        } else {
            vals[lo] * ((hi as f64) - pos) + vals[hi] * (pos - (lo as f64))
        }
    };
    MetricDeltaCi {
        delta: round4(point),
        se: Some(round4(var.max(0.0).sqrt())),
        ci95: Some([round4(q(0.025)), round4(q(0.975))]),
        p_two_sided: Some(round4(p2)),
    }
}

fn paired_stratum_counts_for_group(
    idx_a: &[usize],
    idx_b: &[usize],
    same_group: bool,
    target_flag: bool,
    arr: ContrastEvalArrays<'_>,
) -> (i64, i64) {
    let mut diff = 0i64;
    let mut tot = 0i64;
    for (p, &i) in idx_a.iter().enumerate() {
        if arr.strata[i] != target_flag {
            continue;
        }
        let start = if same_group { p + 1 } else { 0 };
        for &j in &idx_b[start..] {
            if arr.strata[j] != target_flag {
                continue;
            }
            let dh = arr.human[i] - arr.human[j];
            let da = arr.a_z[i] - arr.a_z[j];
            let db = arr.b_z[i] - arr.b_z[j];
            if dh.abs() < DEFAULT_MIN_PAIR_HUMAN_DIFF || da.abs() <= 1e-12 || db.abs() <= 1e-12 {
                continue;
            }
            tot += 1;
            if dh * da > 0.0 {
                diff += 1;
            }
            if dh * db > 0.0 {
                diff -= 1;
            }
        }
    }
    (diff, tot)
}

#[derive(Clone, Copy)]
pub(crate) struct ContrastEvalArrays<'a> {
    pub groups: &'a [Vec<usize>],
    pub human: &'a [f64],
    pub strata: &'a [bool],
    pub a_z: &'a [f64],
    pub a_y: &'a [f64],
    pub b_z: &'a [f64],
    pub b_y: &'a [f64],
}

/// Exact `G x G` group-clustered paired bootstrap over pooled, within-stratum, `canon=True`,
/// `canon=False` concordance, RMSE, and Spearman rho (zero approximation).
#[must_use]
pub(crate) fn group_bootstrap_paired(
    label: &str,
    model_a: &str,
    model_b: &str,
    arr: ContrastEvalArrays<'_>,
    draws: usize,
    seed: u64,
) -> PairedBootstrapContrast {
    let g = arr.groups.len();
    let all_idx: Vec<usize> = (0..arr.human.len()).collect();
    let (aw, bw, tot) = paired_counts_between(&all_idx, &all_idx, true, false, arr);
    let point_conc = if tot > 0 {
        ((aw - bw) as f64) * 100.0 / (tot as f64)
    } else {
        0.0
    };
    let (sw_a, sw_b, stot) = paired_counts_between(&all_idx, &all_idx, true, true, arr);
    let point_strat = if stot > 0 {
        ((sw_a - sw_b) as f64) * 100.0 / (stot as f64)
    } else {
        0.0
    };
    let (ct_d, ct_t) = paired_stratum_counts_for_group(&all_idx, &all_idx, true, true, arr);
    let point_ct = if ct_t > 0 {
        (ct_d as f64) * 100.0 / (ct_t as f64)
    } else {
        0.0
    };
    let (cf_d, cf_t) = paired_stratum_counts_for_group(&all_idx, &all_idx, true, false, arr);
    let point_cf = if cf_t > 0 {
        (cf_d as f64) * 100.0 / (cf_t as f64)
    } else {
        0.0
    };
    let point_rmse = rmse(arr.human, arr.a_y) - rmse(arr.human, arr.b_y);
    let point_rho = spearman_rho(arr.human, arr.a_z).unwrap_or(0.0)
        - spearman_rho(arr.human, arr.b_z).unwrap_or(0.0);

    let mut diff_ab = vec![0i64; g * g];
    let mut tot_ab = vec![0i64; g * g];
    let mut ct_diff_ab = vec![0i64; g * g];
    let mut ct_tot_ab = vec![0i64; g * g];
    let mut cf_diff_ab = vec![0i64; g * g];
    let mut cf_tot_ab = vec![0i64; g * g];
    for ga in 0..g {
        for gb in ga..g {
            let same = ga == gb;
            let (pw, pb, pt) =
                paired_counts_between(&arr.groups[ga], &arr.groups[gb], same, false, arr);
            diff_ab[ga * g + gb] = pw - pb;
            tot_ab[ga * g + gb] = pt;
            let (td, tt) =
                paired_stratum_counts_for_group(&arr.groups[ga], &arr.groups[gb], same, true, arr);
            ct_diff_ab[ga * g + gb] = td;
            ct_tot_ab[ga * g + gb] = tt;
            let (fd, ft) =
                paired_stratum_counts_for_group(&arr.groups[ga], &arr.groups[gb], same, false, arr);
            cf_diff_ab[ga * g + gb] = fd;
            cf_tot_ab[ga * g + gb] = ft;
        }
    }

    let mut rng = SplitMix64::new(seed);
    let mut d_conc = Vec::with_capacity(draws);
    let mut d_strat = Vec::with_capacity(draws);
    let mut d_ct = Vec::with_capacity(draws);
    let mut d_cf = Vec::with_capacity(draws);
    let mut d_rmse = Vec::with_capacity(draws);
    let mut d_rho = Vec::with_capacity(draws);
    let mut counts: BTreeMap<usize, i64> = BTreeMap::new();
    let mut sampled: Vec<usize> = Vec::with_capacity(arr.human.len() + 16);

    for _ in 0..draws {
        counts.clear();
        for _ in 0..g {
            *counts.entry(rng.next_usize(g)).or_insert(0) += 1;
        }
        let active: Vec<(usize, i64)> = counts.iter().map(|(&k, &v)| (k, v)).collect();
        let (mut dd, mut dt, mut td, mut tt, mut fd, mut ft) = (0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
        for (p, &(ga, ca)) in active.iter().enumerate() {
            let c2 = ca * ca;
            let d_idx = ga * g + ga;
            dd += c2 * diff_ab[d_idx];
            dt += c2 * tot_ab[d_idx];
            td += c2 * ct_diff_ab[d_idx];
            tt += c2 * ct_tot_ab[d_idx];
            fd += c2 * cf_diff_ab[d_idx];
            ft += c2 * cf_tot_ab[d_idx];
            for &(gb, cb) in &active[(p + 1)..] {
                let cab = ca * cb;
                let idx = ga * g + gb;
                dd += cab * diff_ab[idx];
                dt += cab * tot_ab[idx];
                td += cab * ct_diff_ab[idx];
                tt += cab * ct_tot_ab[idx];
                fd += cab * cf_diff_ab[idx];
                ft += cab * cf_tot_ab[idx];
            }
        }
        if dt > 0 {
            d_conc.push((dd as f64) * 100.0 / (dt as f64));
        }
        if tt + ft > 0 {
            d_strat.push(((td + fd) as f64) * 100.0 / ((tt + ft) as f64));
        }
        if tt > 0 {
            d_ct.push((td as f64) * 100.0 / (tt as f64));
        }
        if ft > 0 {
            d_cf.push((fd as f64) * 100.0 / (ft as f64));
        }

        sampled.clear();
        for &(ga, ca) in &active {
            for _ in 0..ca {
                sampled.extend_from_slice(&arr.groups[ga]);
            }
        }
        let sh: Vec<f64> = sampled.iter().map(|&i| arr.human[i]).collect();
        let say: Vec<f64> = sampled.iter().map(|&i| arr.a_y[i]).collect();
        let sby: Vec<f64> = sampled.iter().map(|&i| arr.b_y[i]).collect();
        let saz: Vec<f64> = sampled.iter().map(|&i| arr.a_z[i]).collect();
        let sbz: Vec<f64> = sampled.iter().map(|&i| arr.b_z[i]).collect();
        d_rmse.push(rmse(&sh, &say) - rmse(&sh, &sby));
        if let (Some(ra), Some(rb)) = (spearman_rho(&sh, &saz), spearman_rho(&sh, &sbz)) {
            d_rho.push(ra - rb);
        }
    }

    PairedBootstrapContrast {
        label: label.to_owned(),
        model_a: model_a.to_owned(),
        model_b: model_b.to_owned(),
        n_pairs: tot,
        a_wins: aw,
        b_wins: bw,
        conc: summarize_dist(d_conc, point_conc),
        within_stratum_conc: summarize_dist(d_strat, point_strat),
        canon_true_conc: summarize_dist(d_ct, point_ct),
        canon_false_conc: summarize_dist(d_cf, point_cf),
        rmse: summarize_dist(d_rmse, point_rmse),
        spearman: summarize_dist(d_rho, point_rho),
    }
}
