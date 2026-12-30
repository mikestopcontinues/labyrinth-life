//! Pure mathematical kernels for [`super::judge_calibration`]: Euclidean simplex projection,
//! L2-regularized simplex ridge regression, exact tie-adjusted Spearman/Kendall/pairwise metrics,
//! and group-clustered paired bootstrap inference (no anti-conservative all-pairs binomial test).

/// Euclidean projection onto the probability simplex `{ w >= 0, sum(w) = 1 }` (Duchi et al. 2008).
#[must_use]
pub(super) fn project_simplex(v: &[f64]) -> Vec<f64> {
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
        let t = (cssv - 1.0) / ((j + 1) as f64);
        if val > t {
            rho = j;
        }
    }
    let theta = (sorted[..=rho].iter().sum::<f64>() - 1.0) / ((rho + 1) as f64);
    v.iter().map(|&x| (x - theta).max(0.0)).collect()
}

/// Solves `min_{w in Delta^K, b} (1/n) ||Z w + b - y||^2 + lambda ||w - u||^2` with `u_k = 1/K`
/// via deterministic projected gradient descent (closed-form centering eliminates `b`).
#[must_use]
pub(super) fn fit_simplex_ridge(
    z_rows: &[Vec<f64>],
    ys: &[f64],
    k: usize,
    lambda: f64,
) -> Vec<f64> {
    let u = 1.0 / (k.max(1) as f64);
    let mut w = vec![u; k];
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
    let mut c_row = vec![0.0; k];
    for (row, &y) in z_rows.iter().zip(ys.iter()) {
        let yc = y - y_mean;
        for j in 0..k {
            c_row[j] = row[j] - z_mean[j];
        }
        for i in 0..k {
            rhs[i] += c_row[i] * yc;
            let base = i * k;
            for j in 0..k {
                gram[base + j] += c_row[i] * c_row[j];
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

    let mut grad = vec![0.0; k];
    let mut trial = vec![0.0; k];
    for _ in 0..800 {
        for i in 0..k {
            let base = i * k;
            let gw: f64 = (0..k).map(|j| gram[base + j] * w[j]).sum();
            grad[i] = 2.0 * (gw - rhs[i]) + 2.0 * lambda * (w[i] - u);
            trial[i] = w[i] - step * grad[i];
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

/// Fits a non-negative 1D linear calibration `y_hat = clamp(intercept + slope * x, lo, hi)`.
#[must_use]
pub(super) fn fit_monotone_linear_cal(xs: &[f64], ys: &[f64]) -> (f64, f64) {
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
pub(super) fn rmse(xs: &[f64], ys: &[f64]) -> f64 {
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

/// Pairwise ranking concordance skipping human ties (`|h_a - h_b| < min_diff`) and exact pred ties.
#[must_use]
pub(super) fn pairwise_concordance(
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

/// Single shared paired-concordance evaluator used for BOTH the point delta AND every
/// group-clustered bootstrap draw so tie exclusions never disagree.
#[must_use]
pub(super) fn paired_concordance_counts(
    indices: &[usize],
    human: &[f64],
    refit_pred: &[f64],
    base_pred: &[f64],
    min_diff: f64,
) -> (usize, usize, usize) {
    let mut rw = 0usize;
    let mut bw = 0usize;
    let mut tot = 0usize;
    for a in 0..indices.len() {
        let ia = indices[a];
        for &ib in &indices[(a + 1)..] {
            let dh = human[ia] - human[ib];
            let dr = refit_pred[ia] - refit_pred[ib];
            let db = base_pred[ia] - base_pred[ib];
            if dh.abs() < min_diff || dr.abs() <= 1e-12 || db.abs() <= 1e-12 {
                continue;
            }
            tot += 1;
            if dh * dr > 0.0 {
                rw += 1;
            }
            if dh * db > 0.0 {
                bw += 1;
            }
        }
    }
    (rw, bw, tot)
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
        let avg_rank = f64::midpoint(i as f64, (j - 1) as f64) + 1.0;
        for &idx in &order[i..j] {
            ranks[idx] = avg_rank;
        }
        i = j;
    }
    ranks
}

fn pearson_r(xs: &[f64], ys: &[f64]) -> Option<f64> {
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
pub(super) fn spearman_rho(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() < 2 {
        return None;
    }
    pearson_r(&average_ranks(xs), &average_ranks(ys))
}

#[must_use]
pub(super) fn kendall_tau_b(xs: &[f64], ys: &[f64]) -> Option<f64> {
    let n = xs.len();
    if n < 2 {
        return None;
    }
    let mut conc = 0i64;
    let mut disc = 0i64;
    let mut tie_x = 0i64;
    let mut tie_y = 0i64;
    for i in 0..n {
        for j in (i + 1)..n {
            let dx = xs[i] - xs[j];
            let dy = ys[i] - ys[j];
            let tx = dx.abs() <= 1e-12;
            let ty = dy.abs() <= 1e-12;
            if tx && ty {
                continue;
            }
            if tx {
                tie_x += 1;
            } else if ty {
                tie_y += 1;
            } else if dx * dy > 0.0 {
                conc += 1;
            } else {
                disc += 1;
            }
        }
    }
    let n0 = (conc + disc + tie_x + tie_y) as f64;
    let denom = ((n0 - tie_x as f64) * (n0 - tie_y as f64)).sqrt();
    (denom > 1e-12).then(|| ((conc - disc) as f64 / denom).clamp(-1.0, 1.0))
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

/// Group-clustered bootstrap `(se, ci95, p_two_sided)` over the exact same paired-concordance
/// functional as the point estimate. Returns `(None, None, None)` when `< 2` paired groups or
/// `< 2` valid bootstrap draws exist (never emits fake zero-width intervals).
#[must_use]
pub(super) fn group_bootstrap_delta_stats(
    group_indices: &[Vec<usize>],
    human: &[f64],
    refit_pred: &[f64],
    base_pred: &[f64],
    min_diff: f64,
    draws: usize,
    seed: u64,
) -> (Option<f64>, Option<[f64; 2]>, Option<f64>) {
    let g = group_indices.len();
    if g < 2 || draws == 0 {
        return (None, None, None);
    }
    let mut rng = SplitMix64::new(seed);
    let mut deltas = Vec::with_capacity(draws);
    let mut sampled: Vec<usize> = Vec::new();
    for _ in 0..draws {
        sampled.clear();
        for _ in 0..g {
            sampled.extend_from_slice(&group_indices[rng.next_usize(g)]);
        }
        let (rw, bw, tot) =
            paired_concordance_counts(&sampled, human, refit_pred, base_pred, min_diff);
        if tot > 0 {
            deltas.push(((rw as f64) - (bw as f64)) * 100.0 / (tot as f64));
        }
    }
    if deltas.len() < 2 {
        return (None, None, None);
    }
    let nf = deltas.len() as f64;
    let mean = deltas.iter().sum::<f64>() / nf;
    let var = deltas.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / (nf - 1.0);
    let n_pos = deltas.iter().filter(|&&d| d >= 0.0).count() as f64;
    let n_neg = deltas.iter().filter(|&&d| d <= 0.0).count() as f64;
    let p_two_sided = (2.0 * ((n_pos + 1.0) / (nf + 1.0)).min((n_neg + 1.0) / (nf + 1.0))).min(1.0);

    deltas.sort_by(f64::total_cmp);
    let q = |p: f64| -> f64 {
        let pos = p * ((deltas.len() - 1) as f64);
        let lo = pos.floor() as usize;
        let hi = pos.ceil() as usize;
        if lo == hi {
            deltas[lo]
        } else {
            deltas[lo] * ((hi as f64) - pos) + deltas[hi] * (pos - (lo as f64))
        }
    };
    (
        Some(var.max(0.0).sqrt()),
        Some([q(0.025), q(0.975)]),
        Some(p_two_sided),
    )
}
