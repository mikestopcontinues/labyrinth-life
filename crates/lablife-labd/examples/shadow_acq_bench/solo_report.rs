//! Markdown table formatting, Bonferroni multiplicity checks, and paired contrast reporting
//! for Solo Suites 1 and 2.

use crate::metrics::{PairedSummary, format_stability, pooled_latency_p50_p95};
use crate::solo_data::SoloPolicy;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct SoloRunMetrics {
    pub auc_rec_hv: f64,
    pub final_rec_hv: f64,
    pub final_disc_hv: f64,
    pub holdout_rmse: f64,
    pub redundancy: f64,
    pub realized_cost: f64,
    pub mean_score_tau: f64,
    pub batch_latencies_ms: Vec<f64>,
    /// `None` for uninstrumented baselines (`UniformRandom`).
    pub ridge_jit_fb: Option<(usize, usize)>,
    /// `None` for non-sampling selectors (UCB+SD, D-Opt, Random).
    pub sample_nonfinite: Option<usize>,
}

fn find_policy_idx(target: &str) -> Option<usize> {
    SoloPolicy::ALL.iter().position(|p| p.name() == target)
}

pub fn print_solo_table(title: &str, per_policy: &BTreeMap<usize, Vec<SoloRunMetrics>>) {
    println!("\n## {title}\n");
    println!(
        "| Policy | AUC Rec HV | Δ vs Current (95% t-CI) | Final Rec HV | Final Disc HV | Holdout RMSE | Redund. | Mean √τ² | Spend | p50/p95 ms | Jit/FB/NF |"
    );
    println!("| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    let base = &per_policy[&0];
    let n_non_base = SoloPolicy::ALL.len().saturating_sub(1).max(1);
    let bonf_alpha = 0.05 / (n_non_base as f64);
    let mut bonf_wins = Vec::new();
    let mut bonf_losses = Vec::new();

    for (pi, &pol) in SoloPolicy::ALL.iter().enumerate() {
        let runs = &per_policy[&pi];
        let auc =
            PairedSummary::from_samples(&runs.iter().map(|r| r.auc_rec_hv).collect::<Vec<_>>());
        let rec =
            PairedSummary::from_samples(&runs.iter().map(|r| r.final_rec_hv).collect::<Vec<_>>());
        let disc =
            PairedSummary::from_samples(&runs.iter().map(|r| r.final_disc_hv).collect::<Vec<_>>());
        let rmse =
            PairedSummary::from_samples(&runs.iter().map(|r| r.holdout_rmse).collect::<Vec<_>>());
        let red =
            PairedSummary::from_samples(&runs.iter().map(|r| r.redundancy).collect::<Vec<_>>());
        let tau = runs.iter().map(|r| r.mean_score_tau).sum::<f64>() / (runs.len().max(1) as f64);
        let spend = runs.iter().map(|r| r.realized_cost).sum::<f64>() / (runs.len().max(1) as f64);
        let pooled_ms: Vec<f64> = runs
            .iter()
            .flat_map(|r| r.batch_latencies_ms.iter().copied())
            .collect();
        let (p50, p95) = pooled_latency_p50_p95(&pooled_ms);
        let ridge_stats = if runs.iter().all(|r| r.ridge_jit_fb.is_some()) {
            let j: usize = runs
                .iter()
                .filter_map(|r| r.ridge_jit_fb)
                .map(|x| x.0)
                .sum();
            let f: usize = runs
                .iter()
                .filter_map(|r| r.ridge_jit_fb)
                .map(|x| x.1)
                .sum();
            Some((j, f))
        } else {
            None
        };
        let nf_stats = if runs.iter().all(|r| r.sample_nonfinite.is_some()) {
            Some(runs.iter().filter_map(|r| r.sample_nonfinite).sum())
        } else {
            None
        };
        let diffs: Vec<f64> = runs
            .iter()
            .zip(base)
            .map(|(a, b)| a.auc_rec_hv - b.auc_rec_hv)
            .collect();
        let d_sum = PairedSummary::from_samples(&diffs);
        let diff_str = if pi == 0 {
            "—".to_owned()
        } else {
            if d_sum.p_two_sided < bonf_alpha {
                if d_sum.mean > 0.0 {
                    bonf_wins.push(pol.name());
                } else {
                    bonf_losses.push(pol.name());
                }
            }
            format!("{:+.3} ± {:.3}", d_sum.mean, d_sum.ci95)
        };
        println!(
            "| {} | {:.3} | {} | {:.3} | {:.3} | {:.2} | {:.3} | {:.2} | {:.0} | {:.1}/{:.1} | {} |",
            pol.name(),
            auc.mean,
            diff_str,
            rec.mean,
            disc.mean,
            rmse.mean,
            red.mean,
            tau,
            spend,
            p50,
            p95,
            format_stability(ridge_stats, nf_stats),
        );
    }

    println!(
        "\n_Bonferroni family-wise check (`m={n_non_base}`, `α_adj={bonf_alpha:.4}` vs Current default τ²):_ {} win(s), {} loss(es){}{}",
        bonf_wins.len(),
        bonf_losses.len(),
        if bonf_wins.is_empty() {
            String::new()
        } else {
            format!(" — wins: [{}]", bonf_wins.join(", "))
        },
        if bonf_losses.is_empty() {
            String::new()
        } else {
            format!(" — losses: [{}]", bonf_losses.join(", "))
        }
    );

    // Paired contrasts vs Current+KB (both default and calibrated τ²).
    let contrast_pairs = [
        (
            "Cal TS G κ=0.50 − Current+KB (def)",
            "Gaussian TS+KB (κ=0.50, cal τ²)",
            "Current Solo + KB (default τ²)",
        ),
        (
            "Cal TS G κ=1.00 − Current+KB (cal)",
            "Gaussian TS+KB (κ=1.00, cal τ²)",
            "Current Solo + KB (cal τ²)",
        ),
        (
            "Cal TS t5 κ=0.75 − Current+KB (cal)",
            "Student-t5 TS+KB (κ=0.75, cal τ²)",
            "Current Solo + KB (cal τ²)",
        ),
        (
            "Cal TS G κ=0.75 − Current (cal)",
            "Gaussian TS+KB (κ=0.75, cal τ²)",
            "Current Solo (cal τ²)",
        ),
        (
            "Def TS G κ=0.20 − Current+KB (def)",
            "Gaussian TS+KB (κ=0.20, def)",
            "Current Solo + KB (default τ²)",
        ),
    ];
    let mut parts = Vec::new();
    for (lbl, a_name, b_name) in contrast_pairs {
        if let (Some(ai), Some(bi)) = (find_policy_idx(a_name), find_policy_idx(b_name)) {
            let ds: Vec<f64> = per_policy[&ai]
                .iter()
                .zip(&per_policy[&bi])
                .map(|(a, b)| a.auc_rec_hv - b.auc_rec_hv)
                .collect();
            let s = PairedSummary::from_samples(&ds);
            parts.push(format!("{lbl}: {:+.3} ± {:.3}", s.mean, s.ci95));
        }
    }
    println!("_Key paired contrasts (95% t-CI):_ {}", parts.join(" | "));
}
