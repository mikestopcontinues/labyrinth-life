//! Confirmation report structs, paired contrast aggregation, and atomic JSONL persistence.

use super::manifest::{ContrastPairing, ContrastSpec};
use super::stats::{
    ContrastSummary, DirectionalAblationSummary, PerSeedRecord, UnpairedContrastSummary,
    holm_bonferroni, mcnemar_exact_two_sided_p, paired_bootstrap_diff_ci,
    unpaired_bootstrap_diff_ci, unpaired_two_proportion_p, wilson_interval_95,
};
use crate::rng_seed::{SoloRngPurpose, derive_solo_action_seed};
use anyhow::Result;
use lablife_solo_ai::SoloEvalSummary;
use lablife_store::io::atomic_write_bytes;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityControlResult {
    pub entry_id: String,
    pub games: u32,
    pub jsd_seeds: u32,
    pub win_delta: f64,
    pub progress_delta: f64,
    pub policy_jsd: f64,
    pub passed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TierStatsSummary {
    pub wins: u32,
    pub games: u32,
    pub win_rate: f64,
    pub wilson95_lo: f64,
    pub wilson95_hi: f64,
    pub avg_turns: f64,
    pub avg_progress_norm: f64,
    pub clutch_rate: f64,
    pub walking_dead_frac: f64,
    pub stall_rotary_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmEntrySummary {
    pub entry_id: String,
    pub group: String,
    pub config_id: String,
    pub archetype: String,
    pub label: String,
    pub score_total: f64,
    pub score_mn_neutralized_75: f64,
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
    pub sf: f64,
    pub mn: f64,
    pub solo_bgg: f64,
    pub solo_bgg_mn75: f64,
    pub pass_phase0: bool,
    pub tiers: HashMap<String, TierStatsSummary>,
    pub ablations: Vec<DirectionalAblationSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmSummaryReport {
    pub complete: bool,
    pub run_id: String,
    pub manifest_id: String,
    pub manifest_sha256: String,
    pub binary_sha256: Option<String>,
    pub git_sha: String,
    pub git_dirty: bool,
    pub host: String,
    pub completed_at: Option<String>,
    pub deck_mode: String,
    pub seed_namespace: String,
    pub games_per_tier: u32,
    pub jsd_seeds: u32,
    pub base_mp_bgg: f64,
    pub solo_voter_share: f64,
    pub identity_control: Option<IdentityControlResult>,
    pub entries: Vec<ConfirmEntrySummary>,
    pub contrasts: Vec<ContrastSummary>,
    pub unpaired_contrasts: Vec<UnpairedContrastSummary>,
}

pub fn to_tier_stats(summary: &SoloEvalSummary, records: &[PerSeedRecord]) -> TierStatsSummary {
    let wins = records.iter().filter(|r| r.won).count() as u32;
    let games = records.len() as u32;
    let (lo, hi) = wilson_interval_95(wins, games);
    TierStatsSummary {
        wins,
        games,
        win_rate: f64::from(summary.win_rate),
        wilson95_lo: lo,
        wilson95_hi: hi,
        avg_turns: f64::from(summary.avg_turns),
        avg_progress_norm: f64::from(summary.avg_progress_norm),
        clutch_rate: f64::from(summary.clutch_rate),
        walking_dead_frac: f64::from(summary.walking_dead_frac),
        stall_rotary_rate: f64::from(summary.stall_rotary_rate),
    }
}

pub fn discordant_counts(base_recs: &[PerSeedRecord], other_recs: &[PerSeedRecord]) -> (u32, u32) {
    let mut base_only = 0u32;
    let mut other_only = 0u32;
    for (b, o) in base_recs.iter().zip(other_recs.iter()) {
        match (b.won, o.won) {
            (true, false) => base_only += 1,
            (false, true) => other_only += 1,
            (true, true) | (false, false) => {}
        }
    }
    (base_only, other_only)
}

/// Builds same-archetype paired contrasts (`McNemar` + paired bootstrap) and cross-mode unpaired
/// contrasts (two-proportion z-test + independent bootstrap), applying Holm-Bonferroni in
/// separate families per tier (`exp128` primary family vs `clb32` secondary family) and never
/// mixing paired and unpaired families.
pub fn build_contrasts(
    specs: &[ContrastSpec],
    per_seed_by_key: &HashMap<(String, String), Vec<PerSeedRecord>>,
    resamples: usize,
) -> (Vec<ContrastSummary>, Vec<UnpairedContrastSummary>) {
    let mut paired = Vec::new();
    let mut unpaired = Vec::new();

    for spec in specs {
        for tier in ["exp128", "clb32"] {
            let (Some(base_r), Some(cand_r)) = (
                per_seed_by_key.get(&(spec.base_id.clone(), tier.to_owned())),
                per_seed_by_key.get(&(spec.candidate_id.clone(), tier.to_owned())),
            ) else {
                continue;
            };
            let boot_seed = derive_solo_action_seed(
                &format!("boot:{}:{}", spec.base_id, spec.candidate_id),
                base_r.len().min(cand_r.len()) as u32,
                SoloRngPurpose::GameAction,
                tier,
            );
            match spec.pairing {
                ContrastPairing::Paired => {
                    let n = base_r.len().min(cand_r.len()) as u32;
                    let base_wins = base_r.iter().take(n as usize).filter(|r| r.won).count() as u32;
                    let cand_wins = cand_r.iter().take(n as usize).filter(|r| r.won).count() as u32;
                    let (b_only, c_only) =
                        discordant_counts(&base_r[..n as usize], &cand_r[..n as usize]);
                    let pairs: Vec<(bool, bool)> = base_r
                        .iter()
                        .zip(cand_r.iter())
                        .map(|(b, c)| (b.won, c.won))
                        .collect();
                    let (ci_lo, ci_hi) = paired_bootstrap_diff_ci(&pairs, resamples, boot_seed);
                    let p_val = mcnemar_exact_two_sided_p(b_only, c_only);
                    paired.push(ContrastSummary {
                        base_id: spec.base_id.clone(),
                        candidate_id: spec.candidate_id.clone(),
                        tier: tier.to_owned(),
                        n_pairs: n,
                        base_wins,
                        candidate_wins: cand_wins,
                        win_diff_cand_minus_base: (f64::from(cand_wins) - f64::from(base_wins))
                            / f64::from(n.max(1)),
                        bootstrap_ci95_lo: ci_lo,
                        bootstrap_ci95_hi: ci_hi,
                        base_only_wins: b_only,
                        candidate_only_wins: c_only,
                        discordance_rate: f64::from(b_only + c_only) / f64::from(n.max(1)),
                        mcnemar_p_two_sided: p_val,
                        mcnemar_p_holm: p_val,
                    });
                }
                ContrastPairing::Unpaired => {
                    let base_out: Vec<bool> = base_r.iter().map(|r| r.won).collect();
                    let cand_out: Vec<bool> = cand_r.iter().map(|r| r.won).collect();
                    let nb = base_out.len() as u32;
                    let nc = cand_out.len() as u32;
                    let bw = base_out.iter().filter(|&&w| w).count() as u32;
                    let cw = cand_out.iter().filter(|&&w| w).count() as u32;
                    let (ci_lo, ci_hi) =
                        unpaired_bootstrap_diff_ci(&base_out, &cand_out, resamples, boot_seed);
                    let p_val = unpaired_two_proportion_p(bw, nb, cw, nc);
                    unpaired.push(UnpairedContrastSummary {
                        base_id: spec.base_id.clone(),
                        candidate_id: spec.candidate_id.clone(),
                        tier: tier.to_owned(),
                        base_n: nb,
                        candidate_n: nc,
                        base_wins: bw,
                        candidate_wins: cw,
                        win_diff_cand_minus_base: f64::from(cw) / f64::from(nc.max(1))
                            - f64::from(bw) / f64::from(nb.max(1)),
                        bootstrap_ci95_lo: ci_lo,
                        bootstrap_ci95_hi: ci_hi,
                        z_test_p_two_sided: p_val,
                        z_test_p_holm: p_val,
                    });
                }
            }
        }
    }

    // Separate Holm-Bonferroni correction families: primary `exp128` vs secondary `clb32`.
    for tier in ["exp128", "clb32"] {
        let p_idx: Vec<usize> = paired
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (c.tier == tier).then_some(i))
            .collect();
        let p_raw: Vec<f64> = p_idx
            .iter()
            .map(|&i| paired[i].mcnemar_p_two_sided)
            .collect();
        for (&i, adj) in p_idx.iter().zip(holm_bonferroni(&p_raw)) {
            paired[i].mcnemar_p_holm = adj;
        }

        let u_idx: Vec<usize> = unpaired
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (c.tier == tier).then_some(i))
            .collect();
        let u_raw: Vec<f64> = u_idx
            .iter()
            .map(|&i| unpaired[i].z_test_p_two_sided)
            .collect();
        for (&i, adj) in u_idx.iter().zip(holm_bonferroni(&u_raw)) {
            unpaired[i].z_test_p_holm = adj;
        }
    }

    (paired, unpaired)
}

pub fn write_jsonl_atomic(path: &Path, records: &[PerSeedRecord]) -> Result<()> {
    let mut out = String::with_capacity(records.len() * 200);
    for rec in records {
        out.push_str(&serde_json::to_string(rec)?);
        out.push('\n');
    }
    atomic_write_bytes(path, out.as_bytes())?;
    Ok(())
}
