//! Shared benchmark metrics, recommended-set Pareto HV evaluation, exact small-sample paired
//! Student-t confidence intervals (with Cornish-Fisher `df > 30` and incomplete-beta Bonferroni
//! critical values), common-horizon AUC, and pooled latency diagnostics.

use lablife_lab::surrogate::{SparseRow, compute_hypervolume};
use std::path::Path;
use std::process::Command;

/// Exact two-sided Student-t 95% (`alpha = 0.05`, `p = 0.975`) critical values for `df = 1..=30`.
const T_CRIT_975: [f64; 30] = [
    12.7062, 4.3027, 3.1824, 2.7764, 2.5706, 2.4469, 2.3646, 2.3060, 2.2622, 2.2281, 2.2010,
    2.1788, 2.1604, 2.1448, 2.1314, 2.1199, 2.1098, 2.1009, 2.0930, 2.0860, 2.0796, 2.0739, 2.0687,
    2.0639, 2.0595, 2.0555, 2.0518, 2.0484, 2.0452, 2.0423,
];

/// Two-sided Student-t 95% critical value: exact table for `df = 1..=30` and 4-term
/// Cornish-Fisher expansion for `df > 30` (error `< 1e-5`, converging to `1.9599639845`).
#[must_use]
pub fn t_crit_95(df: usize) -> f64 {
    if df == 0 {
        return f64::NAN;
    }
    if df <= T_CRIT_975.len() {
        return T_CRIT_975[df - 1];
    }
    let z = 1.959_963_984_540_054_f64;
    let z2 = z * z;
    let z3 = z2 * z;
    let z5 = z3 * z2;
    let z7 = z5 * z2;
    let z9 = z7 * z2;
    let nu = df as f64;
    let g1 = (z3 + z) / 4.0;
    let g2 = (5.0 * z5 + 16.0 * z3 + 3.0 * z) / 96.0;
    let g3 = (3.0 * z7 + 19.0 * z5 + 17.0 * z3 - 15.0 * z) / 384.0;
    let g4 = (79.0 * z9 + 776.0 * z7 + 1482.0 * z5 - 1920.0 * z3 - 945.0 * z) / 92_160.0;
    z + g1 / nu + g2 / (nu * nu) + g3 / (nu * nu * nu) + g4 / (nu * nu * nu * nu)
}

/// Lanczos log-Gamma approximation (accurate to `< 1e-12` for `x > 0`).
fn ln_gamma(x: f64) -> f64 {
    const COEFFS: [f64; 8] = [
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        return std::f64::consts::PI.ln()
            - (std::f64::consts::PI * x).sin().abs().max(1e-300).ln()
            - ln_gamma(1.0 - x);
    }
    let xm = x - 1.0;
    let mut a = 0.999_999_999_999_809_9;
    for (i, &c) in COEFFS.iter().enumerate() {
        a += c / (xm + (i as f64) + 1.0);
    }
    let t = xm + 7.5;
    0.5 * std::f64::consts::TAU.ln() + (xm + 0.5) * t.ln() - t + a.ln()
}

/// Regularized incomplete Beta function `I_x(a, b)` via modified Lentz continued fraction.
fn beta_inc(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    if x > (a + 1.0) / (a + b + 2.0) {
        return 1.0 - beta_inc(1.0 - x, b, a);
    }
    let front =
        (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp() / a;
    let tiny = 1e-30;
    let qab = a + b;
    let qap = a + 1.0;
    let qam = a - 1.0;
    let mut c = 1.0;
    let mut d = 1.0 - qab * x / qap;
    if d.abs() < tiny {
        d = tiny;
    }
    d = 1.0 / d;
    let mut f = d;
    for m in 1..=200 {
        let mf = m as f64;
        let m2 = 2.0 * mf;
        let aa1 = mf * (b - mf) * x / ((qam + m2) * (a + m2));
        d = 1.0 + aa1 * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1.0 + aa1 / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        f *= c * d;

        let aa2 = -(a + mf) * (qab + mf) * x / ((a + m2) * (qap + m2));
        d = 1.0 + aa2 * d;
        if d.abs() < tiny {
            d = tiny;
        }
        c = 1.0 + aa2 / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let del = c * d;
        f *= del;
        if (del - 1.0).abs() < 1e-12 {
            break;
        }
    }
    (front * f).clamp(0.0, 1.0)
}

/// Exact two-sided Student-t p-value `P(|T_df| >= t_abs)`.
#[must_use]
pub fn student_t_two_sided_p(t_abs: f64, df: usize) -> f64 {
    if df == 0 || !t_abs.is_finite() {
        return f64::NAN;
    }
    let nu = df as f64;
    let x = nu / (nu + t_abs * t_abs);
    beta_inc(x, 0.5 * nu, 0.5).clamp(0.0, 1.0)
}

/// Paired environment-level summary statistic (`mean ± exact 95% Student-t CI`, two-sided `p`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PairedSummary {
    pub mean: f64,
    pub ci95: f64,
    pub p_two_sided: f64,
}

impl PairedSummary {
    #[must_use]
    pub fn from_samples(vals: &[f64]) -> Self {
        let n = vals.len();
        if n == 0 {
            return Self {
                mean: f64::NAN,
                ci95: f64::NAN,
                p_two_sided: f64::NAN,
            };
        }
        let mean = vals.iter().sum::<f64>() / (n as f64);
        if n == 1 {
            return Self {
                mean,
                ci95: f64::NAN,
                p_two_sided: f64::NAN,
            };
        }
        let var = vals.iter().map(|&v| (v - mean).powi(2)).sum::<f64>() / ((n - 1) as f64);
        let se = (var / (n as f64)).sqrt();
        let df = n - 1;
        let p_two_sided = if se <= 1e-15 {
            if mean.abs() <= 1e-15 { 1.0 } else { 0.0 }
        } else {
            student_t_two_sided_p((mean / se).abs(), df)
        };
        Self {
            mean,
            ci95: t_crit_95(df) * se,
            p_two_sided,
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

/// Computes SHA-256 hex digest of a file using system `shasum -a 256` (or `sha256sum`),
/// returning `"unavailable"` cleanly if neither tool is accessible.
#[must_use]
pub fn file_sha256_hex(path: &Path) -> String {
    let run = |prog: &str, args: &[&str]| -> Option<String> {
        let out = Command::new(prog).args(args).arg(path).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8(out.stdout).ok()?;
        s.split_whitespace().next().map(str::to_owned)
    };
    run("shasum", &["-a", "256"])
        .or_else(|| run("sha256sum", &[]))
        .unwrap_or_else(|| "unavailable".to_owned())
}

/// Formats optional `(jitter_escalations, cholesky_fallbacks, nonfinite_draws)` honestly.
#[must_use]
pub fn format_stability(ridge_jit_fb: Option<(usize, usize)>, sample_nf: Option<usize>) -> String {
    match (ridge_jit_fb, sample_nf) {
        (None, None) => "n/a".to_owned(),
        (Some((j, f)), None) => format!("{j}/{f}/n/a"),
        (Some((j, f)), Some(n)) => format!("{j}/{f}/{n}"),
        (None, Some(n)) => format!("n/a/n/a/{n}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t_crit_95_matches_table_and_large_df_expansion() {
        assert!(
            (student_t_two_sided_p(12.706_204_736_432_095, 1) - 0.05).abs() < 1e-10,
            "Cauchy df=1 p-value check failed"
        );
        for df in 1..=30 {
            let tc = t_crit_95(df);
            assert!((tc - T_CRIT_975[df - 1]).abs() < 1e-12);
            let p = student_t_two_sided_p(tc, df);
            assert!((p - 0.05).abs() < 1e-4, "df={df}, tc={tc}, p={p}");
        }
        let cases = [
            (31usize, 2.039_51_f64),
            (40, 2.021_08),
            (60, 2.000_30),
            (120, 1.979_93),
            (1000, 1.962_34),
        ];
        let mut prev = t_crit_95(30);
        for (df, expected) in cases {
            let got = t_crit_95(df);
            assert!(got < prev, "t_crit_95 must decrease with df (df={df})");
            assert!(
                (got - expected).abs() < 2e-5,
                "df={df}: got={got:.6}, expected={expected:.6}"
            );
            prev = got;
        }
    }
}
