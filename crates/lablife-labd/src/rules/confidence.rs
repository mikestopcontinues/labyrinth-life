//! Bayesian optimal-target posterior `P(T_p* = t | data)` computed via 2,000-draw
//! correlated RBF Gaussian-process Thompson sampling + adaptive Gaussian KDE bell curves.

use super::keys::parse_config_key_axes;
use super::model::{JointConfigDetailRecord, TargetCurvePoint};
use lablife_core::{hash_seed, next_rng};
use lablife_lab::surrogate::semantic_cell_key;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const PLAYERS: [i64; 4] = [2, 3, 4, 5];
const RBF_LENGTH_SCALE: f64 = 4.5;
const MONTE_CARLO_DRAWS: usize = 2_000;
const GP_SIGNAL_CORR: f64 = 0.992;

const fn canon_target_for_players(players: i64) -> i64 {
    match players {
        2 => 24,
        3 => 20,
        5 => 16,
        6 => 15,
        _ => 18,
    }
}

/// Smooth KDE bell-curve sample point (`density_pct` scaled to % per integer point target).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetBellPointWire {
    pub target: f64,
    pub density_pct: f64,
}

/// Per-player-count Bayesian optimal-target posterior emitted on `JointConfigDetailRecord`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerTargetPosteriorWire {
    pub players: i64,
    pub targets: Vec<i64>,
    pub prob_by_target: BTreeMap<String, f64>,
    pub bell_curve: Vec<TargetBellPointWire>,
    pub mode_target: i64,
    pub mode_prob: f64,
    pub mean_target: f64,
    pub sd_target: f64,
    pub ci90: [i64; 2],
    pub within_one_prob: f64,
    pub confidence_level: String,
    pub max_density_pct: f64,
}

#[inline]
fn curve_point_utility(pt: &TargetCurvePoint) -> f64 {
    pt.joint_p
        - if pt.p_ok < 0.5 {
            25.0 * (0.5 - pt.p_ok)
        } else {
            0.0
        }
}

struct NormalSampler {
    state: u32,
    spare: Option<f64>,
}

impl NormalSampler {
    fn new(seed: u32) -> Self {
        Self {
            state: seed,
            spare: None,
        }
    }

    fn next_uniform(&mut self) -> f64 {
        let (next, val) = next_rng(self.state);
        self.state = next;
        val
    }

    fn next_normal(&mut self) -> f64 {
        if let Some(val) = self.spare.take() {
            return val;
        }
        let u1 = self.next_uniform().max(1e-12);
        let u2 = self.next_uniform();
        let r = (-2.0 * u1.ln()).sqrt();
        let th = std::f64::consts::TAU * u2;
        self.spare = Some(r * th.sin());
        r * th.cos()
    }
}

/// Lower-triangular Cholesky factor `L` of an `m x m` symmetric positive-definite matrix.
fn cholesky_lower(mat: &[f64], m: usize) -> Vec<f64> {
    let mut lower = vec![0.0f64; m * m];
    for i in 0..m {
        for j in 0..=i {
            let mut sum = mat[i * m + j];
            for k in 0..j {
                sum -= lower[i * m + k] * lower[j * m + k];
            }
            if i == j {
                lower[i * m + j] = sum.max(1e-9).sqrt();
            } else {
                let denom = lower[j * m + j];
                lower[i * m + j] = if denom > 1e-9 { sum / denom } else { 0.0 };
            }
        }
    }
    lower
}

/// Computes the Bayesian optimal-target posterior `P(T_p* = t | data)` for one player count
/// via correlated Gaussian-process Thompson sampling over `raw_points`.
#[must_use]
pub fn compute_player_target_posterior(
    players: i64,
    raw_points: &[&TargetCurvePoint],
    seed_key: &str,
) -> Option<PlayerTargetPosteriorWire> {
    if raw_points.is_empty() {
        return None;
    }
    let mut pts: Vec<&TargetCurvePoint> = raw_points.to_vec();
    pts.sort_by_key(|pt| pt.target);
    let m = pts.len();
    let targets: Vec<i64> = pts.iter().map(|pt| pt.target).collect();
    let canon_t = canon_target_for_players(players);

    if m == 1 {
        let t0 = targets[0];
        let mut prob_by_target = BTreeMap::new();
        prob_by_target.insert(t0.to_string(), 1.0);
        return Some(PlayerTargetPosteriorWire {
            players,
            targets,
            prob_by_target,
            bell_curve: vec![TargetBellPointWire {
                target: t0 as f64,
                density_pct: 100.0,
            }],
            mode_target: t0,
            mode_prob: 1.0,
            mean_target: t0 as f64,
            sd_target: 0.0,
            ci90: [t0, t0],
            within_one_prob: 1.0,
            confidence_level: "high".to_owned(),
            max_density_pct: 100.0,
        });
    }

    let means: Vec<f64> = pts.iter().map(|pt| curve_point_utility(pt)).collect();
    let sds: Vec<f64> = pts
        .iter()
        .map(|pt| (0.55 * pt.se.max(0.0)).max(0.22))
        .collect();

    let mut corr_mat = vec![0.0f64; m * m];
    for i in 0..m {
        corr_mat[i * m + i] = 1.0;
        for j in 0..i {
            let d = ((targets[i] - targets[j]) as f64) / RBF_LENGTH_SCALE;
            let k = GP_SIGNAL_CORR * (-0.5 * d * d).exp();
            corr_mat[i * m + j] = k;
            corr_mat[j * m + i] = k;
        }
    }
    let lower = cholesky_lower(&corr_mat, m);

    let seed = hash_seed(&format!("{seed_key}:bell:p{players}"));
    let mut sampler = NormalSampler::new(seed);
    let mut z = vec![0.0f64; m];
    let mut counts = vec![0u32; m];

    for _ in 0..MONTE_CARLO_DRAWS {
        for zi in &mut z {
            *zi = sampler.next_normal();
        }
        let mut best_idx = 0usize;
        let mut best_val = f64::NEG_INFINITY;
        for i in 0..m {
            let row_off = i * m;
            let mut eps = 0.0;
            for j in 0..=i {
                eps += lower[row_off + j] * z[j];
            }
            let val = means[i] + sds[i] * eps;
            if val > best_val + 1e-9
                || ((val - best_val).abs() <= 1e-9
                    && (targets[i] - canon_t).abs() < (targets[best_idx] - canon_t).abs())
            {
                best_val = val;
                best_idx = i;
            }
        }
        counts[best_idx] += 1;
    }

    let draws_f = MONTE_CARLO_DRAWS as f64;
    let mut prob_by_target = BTreeMap::new();
    let mut mode_idx = 0usize;
    let mut mode_prob = -1.0f64;
    let mut mean_target = 0.0f64;
    for i in 0..m {
        let p = f64::from(counts[i]) / draws_f;
        *prob_by_target.entry(targets[i].to_string()).or_insert(0.0) += p;
        mean_target += (targets[i] as f64) * p;
        if p > mode_prob + 1e-9
            || ((p - mode_prob).abs() <= 1e-9
                && (targets[i] - canon_t).abs() < (targets[mode_idx] - canon_t).abs())
        {
            mode_prob = p;
            mode_idx = i;
        }
    }

    let var_target: f64 = (0..m)
        .map(|i| {
            let p = f64::from(counts[i]) / draws_f;
            let diff = (targets[i] as f64) - mean_target;
            p * diff * diff
        })
        .sum();
    let sd_target = var_target.max(0.0).sqrt();

    let mut cum = 0.0;
    let mut ci_lo = targets[0];
    let mut ci_hi = targets[m - 1];
    let mut found_lo = false;
    let mut found_hi = false;
    for i in 0..m {
        cum += f64::from(counts[i]) / draws_f;
        if !found_lo && cum >= 0.05 {
            ci_lo = targets[i];
            found_lo = true;
        }
        if !found_hi && cum >= 0.95 {
            ci_hi = targets[i];
            found_hi = true;
        }
    }

    let mode_target = targets[mode_idx];
    let within_one_prob: f64 = (0..m)
        .filter(|&i| (targets[i] - mode_target).abs() <= 1)
        .map(|i| f64::from(counts[i]) / draws_f)
        .sum();

    let confidence_level = if within_one_prob >= 0.75 {
        "high"
    } else if within_one_prob >= 0.45 {
        "moderate"
    } else {
        "low"
    }
    .to_owned();

    // Adaptive Gaussian KDE over [t_min..=t_max] at 0.25-pt resolution normalized to 100% area.
    let h = (0.42 * sd_target + 0.45).clamp(0.55, 1.6);
    let norm_const = 1.0 / (h * std::f64::consts::TAU.sqrt());
    let t_min = targets[0] as f64;
    let t_max = targets[m - 1] as f64;
    let step = 0.25f64;
    let steps = (((t_max - t_min) / step).round().max(0.0) as usize) + 1;

    let mut xs = Vec::with_capacity(steps);
    let mut raw_densities = Vec::with_capacity(steps);
    for s in 0..steps {
        let x = ((t_min + (s as f64) * step) * 100.0).round() / 100.0;
        if x > t_max + 1e-6 {
            break;
        }
        let mut d = 0.0;
        for i in 0..m {
            let p = f64::from(counts[i]) / draws_f;
            if p <= 0.0 {
                continue;
            }
            let u = (x - (targets[i] as f64)) / h;
            d += p * norm_const * (-0.5 * u * u).exp();
        }
        xs.push(x);
        raw_densities.push(d);
    }

    let mut area = 0.0;
    for i in 1..raw_densities.len() {
        area += f64::midpoint(raw_densities[i - 1], raw_densities[i]) * step;
    }
    let scale = if area > 1e-9 { 100.0 / area } else { 100.0 };

    let mut bell_curve = Vec::with_capacity(xs.len());
    let mut max_density_pct = 0.0f64;
    for (x, raw_d) in xs.into_iter().zip(raw_densities) {
        let density_pct = (raw_d * scale * 100.0).round() / 100.0;
        if density_pct > max_density_pct {
            max_density_pct = density_pct;
        }
        bell_curve.push(TargetBellPointWire {
            target: x,
            density_pct,
        });
    }

    Some(PlayerTargetPosteriorWire {
        players,
        targets,
        prob_by_target,
        bell_curve,
        mode_target,
        mode_prob,
        mean_target: (mean_target * 10.0).round() / 10.0,
        sd_target: (sd_target * 100.0).round() / 100.0,
        ci90: [ci_lo, ci_hi],
        within_one_prob,
        confidence_level,
        max_density_pct,
    })
}

/// Computes `PlayerTargetPosteriorWire` across `2P..=5P` for all present curve points.
#[must_use]
pub fn compute_all_player_target_posteriors(
    curves: &[TargetCurvePoint],
    seed_key: &str,
) -> Vec<PlayerTargetPosteriorWire> {
    let mut out = Vec::with_capacity(PLAYERS.len());
    for p in PLAYERS {
        let grouped: Vec<&TargetCurvePoint> = curves.iter().filter(|pt| pt.players == p).collect();
        if let Some(post) = compute_player_target_posterior(p, &grouped, seed_key) {
            out.push(post);
        }
    }
    out
}

/// Attaches canonical Rust `semantic_cell_key` to every `TargetCurvePoint` and computes
/// `target_posteriors` on a `JointConfigDetailRecord` (intended for `spawn_blocking`).
pub(crate) fn enrich_detail_curves(key: &str, detail: &mut JointConfigDetailRecord) {
    let Some(curves) = detail.target_curves.as_mut() else {
        return;
    };
    if curves.is_empty() {
        return;
    }
    if let Some(axes) = parse_config_key_axes(key) {
        for pt in curves.iter_mut() {
            if pt.cell_key.is_none() {
                pt.cell_key = Some(semantic_cell_key(
                    &axes,
                    pt.players as usize,
                    pt.target as i16,
                ));
            }
        }
    }
    if detail.target_posteriors.is_none() {
        detail.target_posteriors = Some(compute_all_player_target_posteriors(curves, key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_pt(players: i64, target: i64, joint_p: f64, se: f64, p_ok: f64) -> TargetCurvePoint {
        TargetCurvePoint {
            players,
            target,
            n: 16,
            is_opt: false,
            pm: joint_p,
            se,
            ci90_lo: joint_p - 1.645 * se,
            ci90_hi: joint_p + 1.645 * se,
            turns: 30.0,
            p95: Some(45.0),
            sd_pct: 1.0,
            skill: 80.0,
            pacing: 85.0,
            arc: 80.0,
            fairness: 85.0,
            loss_pct: 5.0,
            p_ok,
            bgg_delta: Some(0.0),
            joint_p,
            cell_key: None,
        }
    }

    #[test]
    fn sharp_peak_produces_high_confidence_narrow_bell_and_unit_area() {
        let pts: Vec<TargetCurvePoint> = (14..=24)
            .map(|t| {
                let d = (t - 20) as f64;
                mk_pt(3, t, 90.0 - 1.5 * d * d, 0.35, 1.0)
            })
            .collect();
        let refs: Vec<&TargetCurvePoint> = pts.iter().collect();
        let post = compute_player_target_posterior(3, &refs, "sharp-test");
        assert!(post.is_some());
        if let Some(p) = post {
            assert_eq!(p.mode_target, 20);
            assert_eq!(p.confidence_level, "high");
            assert!(p.within_one_prob >= 0.95);
            let sum_prob: f64 = p.prob_by_target.values().sum();
            assert!((sum_prob - 1.0).abs() < 1e-6);
            // Trapezoidal area of bell curve should integrate to ~100%
            let mut area = 0.0;
            for w in p.bell_curve.windows(2) {
                area +=
                    f64::midpoint(w[0].density_pct, w[1].density_pct) * (w[1].target - w[0].target);
            }
            assert!(
                (area - 100.0).abs() < 1.0,
                "expected ~100% area, got {area}"
            );
        }
    }

    #[test]
    fn flat_noisy_curve_yields_low_confidence_wide_ci() {
        let pts: Vec<TargetCurvePoint> = (10..=28).map(|t| mk_pt(4, t, 80.0, 4.5, 1.0)).collect();
        let refs: Vec<&TargetCurvePoint> = pts.iter().collect();
        let post = compute_player_target_posterior(4, &refs, "flat-test");
        assert!(post.is_some());
        if let Some(p) = post {
            assert_eq!(p.confidence_level, "low");
            assert!(p.ci90[1] - p.ci90[0] >= 8);
        }
    }

    #[test]
    fn failing_gate_points_are_penalized_heavily() {
        let pts = [mk_pt(2, 16, 95.0, 0.4, 0.1), mk_pt(2, 22, 88.0, 0.4, 0.99)];
        let refs: Vec<&TargetCurvePoint> = pts.iter().collect();
        let post = compute_player_target_posterior(2, &refs, "gate-test");
        assert!(post.is_some());
        if let Some(p) = post {
            assert_eq!(p.mode_target, 22);
        }
    }
}
