//! Shared benchmark metrics, recommended-set Pareto HV evaluation, exact small-sample paired
//! Student-t confidence intervals, common-horizon AUC, and pooled latency diagnostics.

use lablife_lab::surrogate::{SparseRow, compute_hypervolume};

/// Exact two-sided Student-t 95% (`alpha = 0.05`, `p = 0.975`) critical values for `df = 1..=30`.
const T_CRIT_975: [f64; 30] = [
    12.7062, 4.3027, 3.1824, 2.7764, 2.5706, 2.4469, 2.3646, 2.3060, 2.2622, 2.2281, 2.2010,
    2.1788, 2.1604, 2.1448, 2.1314, 2.1199, 2.1098, 2.1009, 2.0930, 2.0860, 2.0796, 2.0739, 2.0687,
    2.0639, 2.0595, 2.0555, 2.0518, 2.0484, 2.0452, 2.0423,
];

/// Paired environment-level summary statistic (`mean ± exact 95% Student-t CI`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PairedSummary {
    pub mean: f64,
    pub ci95: f64,
}

impl PairedSummary {
    #[must_use]
    pub fn from_samples(vals: &[f64]) -> Self {
        let n = vals.len();
        if n == 0 {
            return Self {
                mean: f64::NAN,
                ci95: f64::NAN,
            };
        }
        let mean = vals.iter().sum::<f64>() / (n as f64);
        if n == 1 {
            return Self {
                mean,
                ci95: f64::NAN,
            };
        }
        let var = vals.iter().map(|&v| (v - mean).powi(2)).sum::<f64>() / ((n - 1) as f64);
        let se = (var / (n as f64)).sqrt();
        let df = n - 1;
        let t_crit = if df <= T_CRIT_975.len() {
            T_CRIT_975[df - 1]
        } else {
            1.960
        };
        Self {
            mean,
            ci95: t_crit * se,
        }
    }
}

/// Computes exact 2D Pareto hypervolume of `(score, appeal)` points relative to a frozen reference.
#[must_use]
pub fn hv_2d(pts: &[(f64, f64)], ref_score: f64, ref_appeal: f64) -> f64 {
    compute_hypervolume(pts, ref_score, ref_appeal)
}

/// Selects the top-`k` recommended set strictly from policy-observable posterior estimates
/// `(est_score, est_appeal, feasible)` (exact non-dominated front first, then highest standardized
/// sum up to `k`), and evaluates its TRUE hypervolume using oracle `(true_score, true_appeal, true_feasible)`.
#[must_use]
pub fn recommended_feasible_hv(
    policy_estimates: &[(usize, f64, f64, bool)],
    oracle_truth: &[(f64, f64, bool)],
    rec_k: usize,
    ref_score: f64,
    ref_appeal: f64,
    scales: [f64; 2],
) -> f64 {
    let feas: Vec<(usize, f64, f64)> = policy_estimates
        .iter()
        .filter(|&&(_, s, a, ok)| ok && s.is_finite() && a.is_finite())
        .map(|&(id, s, a, _)| (id, s, a))
        .collect();
    if feas.is_empty() || rec_k == 0 {
        return 0.0;
    }

    let mut is_front = vec![false; feas.len()];
    for i in 0..feas.len() {
        let (_, si, ai) = feas[i];
        let dominated = feas
            .iter()
            .enumerate()
            .any(|(j, &(_, sj, aj))| j != i && sj >= si && aj >= ai && (sj > si || aj > ai));
        is_front[i] = !dominated;
    }

    let mut ranked: Vec<(bool, f64, usize)> = feas
        .iter()
        .enumerate()
        .map(|(idx, &(id, s, a))| {
            let u = (s - ref_score) / scales[0] + (a - ref_appeal) / scales[1];
            (is_front[idx], u, id)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    let rec_true_pts: Vec<(f64, f64)> = ranked
        .into_iter()
        .take(rec_k)
        .filter_map(|(_, _, id)| {
            let (ts, ta, tok) = oracle_truth.get(id).copied()?;
            (tok && ts.is_finite() && ta.is_finite()).then_some((ts, ta))
        })
        .collect();
    hv_2d(&rec_true_pts, ref_score, ref_appeal)
}

/// Evaluates right-continuous trapezoidal AUC over a **common** cost horizon `[c_start, c_end]`.
///
/// Any policy ending early carries forward its terminal recommended HV to `c_end`; any points
/// past `c_end` are linearly interpolated/clipped at `c_end` so every policy is averaged over the
/// exact same denominator `c_end - c_start`.
#[must_use]
pub fn common_horizon_auc(curve: &[(f64, f64)], c_start: f64, c_end: f64) -> f64 {
    let span = c_end - c_start;
    if curve.is_empty() || span <= 1e-12 {
        return 0.0;
    }
    let mut area = 0.0;
    let mut prev_c = c_start;
    let mut prev_v = curve[0].1;
    for &(c_raw, v_raw) in curve.iter().skip(1) {
        let c = c_raw.max(prev_c);
        if c <= c_start {
            prev_v = v_raw;
            continue;
        }
        if c >= c_end {
            let frac = if c > prev_c {
                ((c_end - prev_c) / (c - prev_c)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let v_at_end = prev_v + frac * (v_raw - prev_v);
            area += f64::midpoint(prev_v, v_at_end) * (c_end - prev_c).max(0.0);
            return area / span;
        }
        area += f64::midpoint(prev_v, v_raw) * (c - prev_c);
        prev_c = c;
        prev_v = v_raw;
    }
    if prev_c < c_end {
        area += prev_v * (c_end - prev_c);
    }
    area / span
}

/// Mean pairwise cosine similarity of sparse feature rows inside one batch (lower = more diverse).
#[must_use]
pub fn batch_feature_redundancy(rows: &[&SparseRow]) -> f64 {
    let m = rows.len();
    if m < 2 {
        return 0.0;
    }
    let norms: Vec<f64> = rows
        .iter()
        .map(|r| r.val.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12))
        .collect();
    let mut sum = 0.0;
    let mut pairs = 0usize;
    for i in 0..m {
        for j in (i + 1)..m {
            let mut dot = 0.0;
            for (&ia, &va) in rows[i].idx.iter().zip(&rows[i].val) {
                for (&ib, &vb) in rows[j].idx.iter().zip(&rows[j].val) {
                    if ia == ib {
                        dot += va * vb;
                    }
                }
            }
            sum += (dot / (norms[i] * norms[j])).clamp(-1.0, 1.0);
            pairs += 1;
        }
    }
    if pairs == 0 {
        0.0
    } else {
        sum / (pairs as f64)
    }
}

/// Deterministic addressable standard normal draw keyed by `(env_id, cell_id, block_id, channel)`.
#[must_use]
pub fn keyed_normal(env_id: u64, cell_id: u64, block_id: u64, channel: u64) -> f64 {
    let mix = |mut x: u64| -> u64 {
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    };
    let h1 = mix(env_id.wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ cell_id.wrapping_mul(0x517c_c1b7_2722_0a95)
        ^ block_id.wrapping_mul(0x2545_f491_4f6c_dd1d)
        ^ channel.wrapping_mul(0x94d0_49bb_1331_11eb));
    let h2 = mix(h1 ^ 0xa076_1d64_78bd_642f);
    let u1 = (((h1 >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))).clamp(1e-12, 1.0 - 1e-12);
    let u2 = ((h2 >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
    (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
}

/// Pooled median and 95th percentile across all collected latency samples in milliseconds.
#[must_use]
pub fn pooled_latency_p50_p95(samples_ms: &[f64]) -> (f64, f64) {
    if samples_ms.is_empty() {
        return (0.0, 0.0);
    }
    let mut s = samples_ms.to_vec();
    s.sort_by(f64::total_cmp);
    let p50 = s[s.len() / 2];
    let p95 = s[((s.len() * 95) / 100).min(s.len() - 1)];
    (p50, p95)
}

/// FNV-1a 64-bit fingerprint helper for reproducible dataset metadata logging.
#[must_use]
pub fn fnv1a_step(hash: u64, bytes: &[u8]) -> u64 {
    let mut h = hash;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}
