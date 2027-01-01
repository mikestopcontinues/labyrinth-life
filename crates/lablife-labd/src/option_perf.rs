//! Shared statistical summaries for per-axis rule option performance & confidence across
//! Multi Progress (`GET /api/sweep`) and Solo Progress (`GET /api/solo/sweep-config`).

use lablife_core::hash_seed;
use lablife_lab::surrogate::NormalSampler;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const THOMPSON_DRAWS: usize = 2_000;

/// 4-tier statistical confidence classification shared by Multi and Solo option selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OptionConfidence {
    High,
    Moderate,
    Low,
    Untested,
}

/// Performance & statistical certainty summary for one option value inside a rule axis family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionPerfEntryWire {
    pub value: String,
    pub mean_score: Option<f64>,
    pub delta_vs_mean: Option<f64>,
    pub delta_vs_leader: Option<f64>,
    /// Posterior SE of `delta_vs_mean` when `>= 2` options are tested in the family, or marginal
    /// posterior SD `sqrt(cov[0,0])` when only a single option has been tested.
    pub delta_se: Option<f64>,
    pub p_best: Option<f64>,
    pub confidence: OptionConfidence,
    pub measured_count: usize,
    pub high_fidelity_count: usize,
    pub best_observed: Option<f64>,
}

/// Performance & statistical certainty summary for all options in one rule axis family.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionFamilyPerfWire {
    pub axis: String,
    pub metric_label: String,
    pub leader_value: Option<String>,
    pub spread: f64,
    pub total_measured: usize,
    pub options: BTreeMap<String, OptionPerfEntryWire>,
}

/// Input bundle describing one option level before family-level contrast synthesis.
#[derive(Debug, Clone)]
pub struct OptionLevelEvidence {
    pub value: String,
    pub mean_score: f64,
    pub measured_count: usize,
    pub high_fidelity_count: usize,
    pub best_observed: Option<f64>,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Classifies estimate confidence from sample support (`measured_count`) and posterior standard
/// error (`delta_se` on a 0–100 score scale). Intentionally does not require high-fidelity
/// promotions so clearly dominated options pruned during screening still report high confidence.
#[must_use]
pub fn classify_option_confidence(measured_count: usize, delta_se: f64) -> OptionConfidence {
    if measured_count == 0 || !delta_se.is_finite() {
        return OptionConfidence::Untested;
    }
    if measured_count >= 20 && delta_se <= 0.65 {
        OptionConfidence::High
    } else if measured_count >= 6 && delta_se <= 1.60 {
        OptionConfidence::Moderate
    } else {
        OptionConfidence::Low
    }
}

/// Lower-triangular Cholesky factor `L` of an `m x m` symmetric positive-semidefinite matrix.
fn cholesky_lower_psd(mat: &[f64], m: usize) -> Vec<f64> {
    let mut lower = vec![0.0f64; m * m];
    for i in 0..m {
        for j in 0..=i {
            let mut sum = mat[i * m + j];
            if i == j {
                sum += 1e-9;
            }
            for k in 0..j {
                sum -= lower[i * m + k] * lower[j * m + k];
            }
            if i == j {
                lower[i * m + j] = sum.max(1e-12).sqrt();
            } else {
                let denom = lower[j * m + j];
                lower[i * m + j] = if denom > 1e-12 { sum / denom } else { 0.0 };
            }
        }
    }
    lower
}

/// Estimates correlated Thompson `P(best in family)` across `m` tested options via
/// `THOMPSON_DRAWS` deterministic multivariate normal draws from `(means, cov)`.
fn compute_thompson_p_best(means: &[f64], cov: &[f64], seed_key: &str) -> Vec<f64> {
    let m = means.len();
    if m == 0 {
        return Vec::new();
    }
    if m == 1 {
        return vec![1.0];
    }
    let lower = cholesky_lower_psd(cov, m);
    let mut sampler = NormalSampler::new(hash_seed(seed_key));
    let mut z = vec![0.0f64; m];
    let mut wins = vec![0u32; m];

    for _ in 0..THOMPSON_DRAWS {
        for slot in &mut z {
            *slot = sampler.sample();
        }
        let mut best_idx = 0usize;
        let mut best_val = f64::NEG_INFINITY;
        for (i, &mean_i) in means.iter().enumerate() {
            let row_off = i * m;
            let mut eps = 0.0;
            for j in 0..=i {
                eps += lower[row_off + j] * z[j];
            }
            let draw = mean_i + eps;
            if draw > best_val {
                best_val = draw;
                best_idx = i;
            }
        }
        wins[best_idx] += 1;
    }

    let inv = 1.0 / (THOMPSON_DRAWS as f64);
    wins.into_iter()
        .map(|c| round3(f64::from(c) * inv))
        .collect()
}

/// Synthesizes an [`OptionFamilyPerfWire`] from per-level marginal means, full `K x K`
/// posterior covariance, and observed sample counts. Untested levels (`measured_count == 0`)
/// are masked to [`OptionConfidence::Untested`] and excluded from the family mean and leader.
#[must_use]
pub fn build_family_perf_from_posterior(
    axis: &str,
    metric_label: &str,
    levels: &[OptionLevelEvidence],
    full_cov: &[f64],
    seed_key: &str,
) -> OptionFamilyPerfWire {
    let k = levels.len();
    let tested_indices: Vec<usize> = levels
        .iter()
        .enumerate()
        .filter_map(|(idx, lv)| (lv.measured_count > 0 && lv.mean_score.is_finite()).then_some(idx))
        .collect();
    let total_measured: usize = tested_indices
        .iter()
        .map(|&idx| levels[idx].measured_count)
        .sum();

    if tested_indices.is_empty() {
        let mut options = BTreeMap::new();
        for lv in levels {
            options.insert(
                lv.value.clone(),
                OptionPerfEntryWire {
                    value: lv.value.clone(),
                    mean_score: None,
                    delta_vs_mean: None,
                    delta_vs_leader: None,
                    delta_se: None,
                    p_best: None,
                    confidence: OptionConfidence::Untested,
                    measured_count: 0,
                    high_fidelity_count: 0,
                    best_observed: None,
                },
            );
        }
        return OptionFamilyPerfWire {
            axis: axis.to_owned(),
            metric_label: metric_label.to_owned(),
            leader_value: None,
            spread: 0.0,
            total_measured: 0,
            options,
        };
    }

    let t = tested_indices.len();
    let t_f = t as f64;
    let sub_means: Vec<f64> = tested_indices
        .iter()
        .map(|&idx| levels[idx].mean_score)
        .collect();
    let mut sub_cov = vec![0.0f64; t * t];
    if full_cov.len() >= k * k {
        for (a, &ia) in tested_indices.iter().enumerate() {
            for (b, &ib) in tested_indices.iter().enumerate() {
                let v = full_cov[ia * k + ib];
                sub_cov[a * t + b] = if v.is_finite() { v } else { 0.0 };
            }
        }
    }

    let family_mean = sub_means.iter().sum::<f64>() / t_f;
    let mut leader_sub_idx = 0usize;
    let mut min_mean = f64::INFINITY;
    let mut max_mean = f64::NEG_INFINITY;
    for (pos, &idx) in tested_indices.iter().enumerate() {
        let m = sub_means[pos];
        if m < min_mean {
            min_mean = m;
        }
        if m > max_mean {
            max_mean = m;
        }
        let best_idx = tested_indices[leader_sub_idx];
        let best_m = sub_means[leader_sub_idx];
        let is_better = m > best_m + 1e-9
            || ((m - best_m).abs() <= 1e-9
                && (levels[idx].measured_count > levels[best_idx].measured_count
                    || (levels[idx].measured_count == levels[best_idx].measured_count
                        && levels[idx].value < levels[best_idx].value)));
        if is_better {
            leader_sub_idx = pos;
        }
    }
    let leader_mean = sub_means[leader_sub_idx];
    let leader_value = Some(levels[tested_indices[leader_sub_idx]].value.clone());
    let spread = round2((max_mean - min_mean).max(0.0));

    let p_best_vec = compute_thompson_p_best(&sub_means, &sub_cov, seed_key);

    // Exact SE of `(mu_i - family_mean)` = sqrt(c^T sub_cov c), where `c_i = 1 - 1/T`, `c_j = -1/T`.
    // When `T == 1`, fall back to marginal posterior SD `sqrt(sub_cov[0, 0])`.
    let mut delta_ses = vec![0.0f64; t];
    if t == 1 {
        delta_ses[0] = sub_cov[0].max(0.0).sqrt();
    } else {
        for (i, slot) in delta_ses.iter_mut().enumerate() {
            let mut var = 0.0;
            for a in 0..t {
                let ca = if a == i { 1.0 - 1.0 / t_f } else { -1.0 / t_f };
                let row_off = a * t;
                for b in 0..t {
                    let cb = if b == i { 1.0 - 1.0 / t_f } else { -1.0 / t_f };
                    var += ca * cb * sub_cov[row_off + b];
                }
            }
            *slot = var.max(0.0).sqrt();
        }
    }

    let mut tested_pos_by_idx = BTreeMap::new();
    for (pos, &idx) in tested_indices.iter().enumerate() {
        tested_pos_by_idx.insert(idx, pos);
    }

    let mut options = BTreeMap::new();
    for (idx, lv) in levels.iter().enumerate() {
        if let Some(&pos) = tested_pos_by_idx.get(&idx) {
            let se = delta_ses[pos];
            let conf = classify_option_confidence(lv.measured_count, se);
            options.insert(
                lv.value.clone(),
                OptionPerfEntryWire {
                    value: lv.value.clone(),
                    mean_score: Some(round2(lv.mean_score)),
                    delta_vs_mean: Some(round2(lv.mean_score - family_mean)),
                    delta_vs_leader: Some(round2(lv.mean_score - leader_mean)),
                    delta_se: Some(round2(se)),
                    p_best: Some(p_best_vec[pos]),
                    confidence: conf,
                    measured_count: lv.measured_count,
                    high_fidelity_count: lv.high_fidelity_count,
                    best_observed: lv.best_observed.filter(|v| v.is_finite()).map(round2),
                },
            );
        } else {
            options.insert(
                lv.value.clone(),
                OptionPerfEntryWire {
                    value: lv.value.clone(),
                    mean_score: None,
                    delta_vs_mean: None,
                    delta_vs_leader: None,
                    delta_se: None,
                    p_best: None,
                    confidence: OptionConfidence::Untested,
                    measured_count: 0,
                    high_fidelity_count: 0,
                    best_observed: None,
                },
            );
        }
    }

    OptionFamilyPerfWire {
        axis: axis.to_owned(),
        metric_label: metric_label.to_owned(),
        leader_value,
        spread,
        total_measured,
        options,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_clear_winner_masks_untested_and_keeps_p_best_normalized() {
        let levels = vec![
            OptionLevelEvidence {
                value: "strong".to_owned(),
                mean_score: 83.0,
                measured_count: 120,
                high_fidelity_count: 40,
                best_observed: Some(88.2),
            },
            OptionLevelEvidence {
                value: "weak".to_owned(),
                mean_score: 79.0,
                measured_count: 110,
                high_fidelity_count: 10,
                best_observed: Some(83.1),
            },
            OptionLevelEvidence {
                value: "untested".to_owned(),
                mean_score: 99.0,
                measured_count: 0,
                high_fidelity_count: 0,
                best_observed: None,
            },
        ];
        // Diagonal variances: 0.04, 0.04, 9.0
        let cov = vec![0.04, 0.0, 0.0, 0.0, 0.04, 0.0, 0.0, 0.0, 9.0];
        let fam = build_family_perf_from_posterior("cmd", "Combined", &levels, &cov, "test-seed");
        assert_eq!(fam.leader_value.as_deref(), Some("strong"));
        assert!((fam.spread - 4.0).abs() < 1e-6);
        assert_eq!(fam.total_measured, 230);

        let strong = fam.options.get("strong");
        let weak = fam.options.get("weak");
        let untested = fam.options.get("untested");
        assert!(strong.is_some() && weak.is_some() && untested.is_some());
        if let (Some(s), Some(w), Some(u)) = (strong, weak, untested) {
            assert_eq!(s.confidence, OptionConfidence::High);
            assert_eq!(w.confidence, OptionConfidence::High);
            assert_eq!(s.delta_vs_mean, Some(2.0));
            assert_eq!(w.delta_vs_mean, Some(-2.0));
            assert_eq!(s.delta_vs_leader, Some(0.0));
            assert_eq!(w.delta_vs_leader, Some(-4.0));
            assert!(s.p_best.unwrap_or(0.0) > 0.99);
            assert!(w.p_best.unwrap_or(1.0) < 0.01);
            // Untested must never pollute family mean or leak prior score.
            assert_eq!(u.confidence, OptionConfidence::Untested);
            assert_eq!(u.mean_score, None);
            assert_eq!(u.delta_vs_mean, None);
            assert_eq!(u.p_best, None);
        }
    }

    #[test]
    fn noisy_small_sample_yields_low_confidence_and_split_p_best() {
        let levels = vec![
            OptionLevelEvidence {
                value: "a".to_owned(),
                mean_score: 80.2,
                measured_count: 4,
                high_fidelity_count: 0,
                best_observed: Some(81.0),
            },
            OptionLevelEvidence {
                value: "b".to_owned(),
                mean_score: 80.0,
                measured_count: 4,
                high_fidelity_count: 0,
                best_observed: Some(80.8),
            },
        ];
        let cov = vec![4.0, 0.0, 0.0, 4.0];
        let fam = build_family_perf_from_posterior("tie", "Solo Score", &levels, &cov, "tie-seed");
        if let (Some(a), Some(b)) = (fam.options.get("a"), fam.options.get("b")) {
            assert_eq!(a.confidence, OptionConfidence::Low);
            assert_eq!(b.confidence, OptionConfidence::Low);
            let pa = a.p_best.unwrap_or(0.0);
            let pb = b.p_best.unwrap_or(0.0);
            assert!((pa + pb - 1.0).abs() < 0.01);
            assert!(
                pa > 0.35 && pa < 0.70,
                "expected near-50/50 split, got {pa}"
            );
        }
    }
}
