//! Validation & stride helpers shared by [`super::FactorSpace`] and [`super::CartesianSpace`].

use super::types::SweepSamplerConfig;
use lablife_core::AxisId;
use std::collections::HashSet;

const fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

pub(super) fn pick_coprime_stride(n: usize) -> usize {
    if n <= 2 {
        return 1;
    }
    let mut s = ((n as f64 * 0.618_033_988_75) as usize).max(1) | 1;
    while s < n && gcd(s, n) != 1 {
        s += 2;
    }
    if s < n { s } else { 1 }
}

pub(super) fn dedup_strings(xs: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(xs.len());
    for s in xs {
        if seen.insert(s.clone()) {
            out.push(s.clone());
        }
    }
    out
}

pub(super) fn validate_sweep_axis_values(
    raw: &[String],
    axis: AxisId,
) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(raw.len());
    for s in raw {
        let norm = axis
            .normalize_sweep_option(s)
            .ok_or_else(|| format!("unknown {}: {s}", axis.sweep_key()))?;
        out.push(norm.to_owned());
    }
    Ok(dedup_strings(&out))
}

pub(super) fn validate_optional_axis(raw: &[String], axis: AxisId) -> Result<Vec<String>, String> {
    if raw.is_empty() {
        return Ok(vec![axis.rules_default().to_owned()]);
    }
    validate_sweep_axis_values(raw, axis)
}

pub(super) fn validate_sampler_config(sampler: &SweepSamplerConfig) -> Result<(), String> {
    if sampler.batch_games == 0 {
        return Err("invalid sampler.batchGames: must be > 0".to_owned());
    }
    if sampler.max_cell_n == 0 {
        return Err("invalid sampler.maxCellN: must be > 0".to_owned());
    }
    if !sampler.frontier_alpha.is_finite() || !(0.0..=1.0).contains(&sampler.frontier_alpha) {
        return Err(format!(
            "invalid sampler.frontierAlpha: {} (must be finite in 0..=1)",
            sampler.frontier_alpha
        ));
    }
    if !sampler.open_weight.is_finite() || !(0.0..=1.0).contains(&sampler.open_weight) {
        return Err(format!(
            "invalid sampler.openWeight: {} (must be finite in 0..=1)",
            sampler.open_weight
        ));
    }
    Ok(())
}
