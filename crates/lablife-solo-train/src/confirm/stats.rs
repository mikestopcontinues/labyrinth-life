//! Statistical helpers, directional ablation diagnostics, `MN=75` sensitivity reporting,
//! per-seed JSONL records, and exact aggregate reconciliation for `lablife-solo-az confirm`.

use anyhow::Result;
use lablife_solo::types::SplitMix64;
use lablife_solo_ai::{SoloEvalSummary, SoloGameResult, SoloScoreBreakdown};
use serde::{Deserialize, Serialize};

/// Per-seed persisted record written to `per_seed.jsonl` for paired McNemar/bootstrap analysis.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PerSeedRecord {
    pub entry_id: String,
    pub config_id: String,
    pub archetype: String,
    pub tier: String,
    pub ablation: Option<String>,
    pub seed_idx: u32,
    pub deal_seed: String,
    pub action_seed: u64,
    pub deck_mode: String,
    pub won: bool,
    pub turns: u32,
    pub progress_norm: f32,
    pub scoring_entries: u32,
    pub unique_scored_coords: u32,
    pub clutch: bool,
    pub defeat_reason: Option<String>,
}

/// Metadata identifying a single persisted replicate record.
#[derive(Debug, Clone, Copy)]
pub struct PerSeedMeta<'a> {
    pub entry_id: &'a str,
    pub config_id: &'a str,
    pub archetype: &'a str,
    pub tier: &'a str,
    pub ablation: Option<&'a str>,
    pub seed_idx: u32,
    pub deal_seed: &'a str,
    pub action_seed: u64,
    pub deck_mode: &'a str,
}

impl PerSeedRecord {
    #[must_use]
    pub fn from_game_result(meta: PerSeedMeta<'_>, r: &SoloGameResult) -> Self {
        Self {
            entry_id: meta.entry_id.to_owned(),
            config_id: meta.config_id.to_owned(),
            archetype: meta.archetype.to_owned(),
            tier: meta.tier.to_owned(),
            ablation: meta.ablation.map(str::to_owned),
            seed_idx: meta.seed_idx,
            deal_seed: meta.deal_seed.to_owned(),
            action_seed: meta.action_seed,
            deck_mode: meta.deck_mode.to_owned(),
            won: r.won,
            turns: r.turns,
            progress_norm: r.progress_norm,
            scoring_entries: r.scoring_entries,
            unique_scored_coords: r.unique_scored_coords_cnt,
            clutch: r.clutch,
            defeat_reason: r.defeat_reason.clone(),
        }
    }
}

/// Checks exact reconciliation between persisted per-seed records and summarized `SoloEvalSummary`.
pub fn reconcile_per_seed_summary(
    records: &[PerSeedRecord],
    summary: &SoloEvalSummary,
) -> Result<()> {
    if records.len() != summary.num_games as usize {
        anyhow::bail!(
            "reconcile count mismatch for {} ({}): {} records vs {} summary games",
            summary.label,
            summary.agent_tier,
            records.len(),
            summary.num_games
        );
    }
    if records.is_empty() {
        return Ok(());
    }
    let n = records.len() as f32;
    let wr = records.iter().filter(|r| r.won).count() as f32 / n;
    let avg_t = records.iter().map(|r| r.turns as f32).sum::<f32>() / n;
    let avg_p = records.iter().map(|r| r.progress_norm).sum::<f32>() / n;
    if (wr - summary.win_rate).abs() > 1e-6 {
        anyhow::bail!(
            "reconcile win_rate mismatch for {} ({}): {wr} vs {}",
            summary.label,
            summary.agent_tier,
            summary.win_rate
        );
    }
    if (avg_t - summary.avg_turns).abs() > 1e-4 {
        anyhow::bail!(
            "reconcile avg_turns mismatch for {} ({}): {avg_t} vs {}",
            summary.label,
            summary.agent_tier,
            summary.avg_turns
        );
    }
    if (avg_p - summary.avg_progress_norm).abs() > 1e-5 {
        anyhow::bail!(
            "reconcile avg_progress_norm mismatch for {} ({}): {avg_p} vs {}",
            summary.label,
            summary.agent_tier,
            summary.avg_progress_norm
        );
    }
    Ok(())
}

/// Exact 95% Wilson score confidence interval for binomial proportion `wins / n`.
#[must_use]
pub fn wilson_interval_95(wins: u32, n: u32) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    let z = 1.959_963_984_540_054_f64;
    let nf = f64::from(n);
    let p = f64::from(wins) / nf;
    let z2 = z * z;
    let denom = 1.0 + z2 / nf;
    let center = (p + z2 / (2.0 * nf)) / denom;
    let half = (z * ((p * (1.0 - p) + z2 / (4.0 * nf)) / nf).sqrt()) / denom;
    (
        (center - half).clamp(0.0, 1.0),
        (center + half).clamp(0.0, 1.0),
    )
}

/// Exact two-sided `McNemar` binomial p-value for discordant pair counts `(b, c)`.
#[must_use]
pub fn mcnemar_exact_two_sided_p(b: u32, c: u32) -> f64 {
    let n = b + c;
    if n == 0 {
        return 1.0;
    }
    let k = b.min(c);
    // Compute in log-space to avoid overflow for large n.
    let ln2 = std::f64::consts::LN_2;
    let mut ln_fact = vec![0.0_f64; (n + 1) as usize];
    for i in 1..=(n as usize) {
        ln_fact[i] = ln_fact[i - 1] + (i as f64).ln();
    }
    let mut tail = 0.0_f64;
    for i in 0..=(k as usize) {
        let log_p = ln_fact[n as usize] - ln_fact[i] - ln_fact[n as usize - i] - (n as f64) * ln2;
        tail += log_p.exp();
    }
    (2.0 * tail).min(1.0)
}

/// Holm-Bonferroni step-down adjusted p-values preserving original index ordering.
#[must_use]
pub fn holm_bonferroni(p_values: &[f64]) -> Vec<f64> {
    let m = p_values.len();
    if m == 0 {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| p_values[a].total_cmp(&p_values[b]));
    let mut adjusted = vec![0.0_f64; m];
    let mut running_max = 0.0_f64;
    for (rank, &idx) in order.iter().enumerate() {
        let mult = (m - rank) as f64;
        let val = (p_values[idx] * mult).min(1.0);
        running_max = running_max.max(val);
        adjusted[idx] = running_max;
    }
    adjusted
}

/// Standard 0-based empirical bootstrap quantile indices `(lo, hi)` for 95% two-sided CI
/// using `ceil(p * B) - 1` (clamped to `0..B-1`; at `B = 2000`, returns `(49, 1949)`).
#[must_use]
pub fn bootstrap_quantile_indices(resamples: usize) -> (usize, usize) {
    if resamples == 0 {
        return (0, 0);
    }
    let idx = |p: f64| -> usize {
        ((p * resamples as f64).ceil() as usize)
            .saturating_sub(1)
            .min(resamples - 1)
    };
    (idx(0.025), idx(0.975))
}

/// Paired bootstrap 95% confidence interval for mean difference `(cand - base)` over aligned pairs.
/// Uses 0-based empirical quantiles from [`bootstrap_quantile_indices`] (`ceil(p * B) - 1`).
#[must_use]
pub fn paired_bootstrap_diff_ci(pairs: &[(bool, bool)], resamples: usize, seed: u64) -> (f64, f64) {
    let n = pairs.len();
    if n == 0 || resamples == 0 {
        return (0.0, 0.0);
    }
    let mut rng = SplitMix64::new(seed);
    let mut samples = Vec::with_capacity(resamples);
    let inv_n = 1.0 / n as f64;
    for _ in 0..resamples {
        let mut diff_sum = 0.0_f64;
        for _ in 0..n {
            let idx = rng.gen_range_usize(n);
            let (base_w, cand_w) = pairs[idx];
            diff_sum += f64::from(u8::from(cand_w)) - f64::from(u8::from(base_w));
        }
        samples.push(diff_sum * inv_n);
    }
    samples.sort_by(f64::total_cmp);
    let (lo_idx, hi_idx) = bootstrap_quantile_indices(resamples);
    (samples[lo_idx], samples[hi_idx])
}

/// Independent (unpaired) bootstrap 95% CI for `(cand_rate - base_rate)` when two arms do NOT
/// share board deals (e.g., cross-mode contrasts). Uses [`bootstrap_quantile_indices`].
#[must_use]
pub fn unpaired_bootstrap_diff_ci(
    base_outcomes: &[bool],
    cand_outcomes: &[bool],
    resamples: usize,
    seed: u64,
) -> (f64, f64) {
    let nb = base_outcomes.len();
    let nc = cand_outcomes.len();
    if nb == 0 || nc == 0 || resamples == 0 {
        return (0.0, 0.0);
    }
    let mut rng = SplitMix64::new(seed);
    let mut samples = Vec::with_capacity(resamples);
    let inv_nb = 1.0 / nb as f64;
    let inv_nc = 1.0 / nc as f64;
    for _ in 0..resamples {
        let mut bw = 0u32;
        for _ in 0..nb {
            bw += u32::from(base_outcomes[rng.gen_range_usize(nb)]);
        }
        let mut cw = 0u32;
        for _ in 0..nc {
            cw += u32::from(cand_outcomes[rng.gen_range_usize(nc)]);
        }
        samples.push(f64::from(cw) * inv_nc - f64::from(bw) * inv_nb);
    }
    samples.sort_by(f64::total_cmp);
    let (lo_idx, hi_idx) = bootstrap_quantile_indices(resamples);
    (samples[lo_idx], samples[hi_idx])
}

/// Abramowitz & Stegun 7.1.26 approximation of `erfc(x)` (`x >= 0`, max abs error `< 1.5e-7`).
fn erfc_approx(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    (poly * (-x * x).exp()).clamp(0.0, 1.0)
}

/// Unpooled two-sided normal-approximation p-value for independent binomial win counts.
#[must_use]
pub fn unpaired_two_proportion_p(base_wins: u32, base_n: u32, cand_wins: u32, cand_n: u32) -> f64 {
    if base_n == 0 || cand_n == 0 {
        return 1.0;
    }
    let nb = f64::from(base_n);
    let nc = f64::from(cand_n);
    let p1 = f64::from(base_wins) / nb;
    let p2 = f64::from(cand_wins) / nc;
    let var = p1 * (1.0 - p1) / nb + p2 * (1.0 - p2) / nc;
    if var <= 0.0 {
        return if (p2 - p1).abs() < 1e-12 { 1.0 } else { 0.0 };
    }
    let z = (p2 - p1).abs() / var.sqrt();
    erfc_approx(z / std::f64::consts::SQRT_2)
}

/// Predeclared expected sign for directional effectiveness `s * ΔW` where `ΔW = W_on - W_off`.
/// `+1`: helper/advantage rule; `-1`: challenge/obstacle rule; `0`: mixed/situational mechanism.
#[must_use]
pub fn ablation_expected_sign(kind: &str) -> i8 {
    match kind {
        "dead-charm-command-120"
        | "no-stalker-stun"
        | "no-gap-pause"
        | "no-muse"
        | "no-dual-lens"
        | "no-taste-persona" => 1,
        "no-diva-selfie" | "no-erosion" => -1,
        _ => 0,
    }
}

/// Replaces the `MN` pillar (10% weight) with a neutral `75.0` constant for sensitivity checks.
#[must_use]
pub fn compute_mn_neutralized_total(sc: &SoloScoreBreakdown) -> f64 {
    0.25 * f64::from(sc.sk)
        + 0.20 * f64::from(sc.dr)
        + 0.20 * f64::from(sc.tn)
        + 0.15 * f64::from(sc.ae)
        + 0.10 * f64::from(sc.sf)
        + 0.10 * 75.0
}

/// Paired summary comparing `candidate` vs `base` on identical deals (`Exp128` and `Clb32`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContrastSummary {
    pub base_id: String,
    pub candidate_id: String,
    pub tier: String,
    pub n_pairs: u32,
    pub base_wins: u32,
    pub candidate_wins: u32,
    pub win_diff_cand_minus_base: f64,
    pub bootstrap_ci95_lo: f64,
    pub bootstrap_ci95_hi: f64,
    pub base_only_wins: u32,
    pub candidate_only_wins: u32,
    pub discordance_rate: f64,
    pub mcnemar_p_two_sided: f64,
    pub mcnemar_p_holm: f64,
}

/// Unpaired cross-mode summary comparing independent arms (never index-zipped `McNemar`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnpairedContrastSummary {
    pub base_id: String,
    pub candidate_id: String,
    pub tier: String,
    pub base_n: u32,
    pub candidate_n: u32,
    pub base_wins: u32,
    pub candidate_wins: u32,
    pub win_diff_cand_minus_base: f64,
    pub bootstrap_ci95_lo: f64,
    pub bootstrap_ci95_hi: f64,
    pub z_test_p_two_sided: f64,
    pub z_test_p_holm: f64,
}

/// Directional effectiveness and diagnostic record for one enabled ablation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectionalAblationSummary {
    pub kind: String,
    pub expected_sign: i8,
    pub win_delta_on_minus_off: f64,
    pub signed_effectiveness: f64,
    pub progress_delta_on_minus_off: f64,
    pub policy_jsd: f64,
    pub outcome_seeds: u32,
    pub jsd_seeds: u32,
    pub base_only_wins: u32,
    pub ablated_only_wins: u32,
    pub discordance_rate: f64,
    pub mcnemar_p_two_sided: f64,
    pub aligned_with_expectation: Option<bool>,
}
