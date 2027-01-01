//! Markdown table formatting, Bonferroni multiplicity checks, stratified ρ breakdowns, and
//! direct paired contrasts (`KB-on − KB-off`, `D-opt hybrid − no-floor`, `Student-t5 − Gaussian`)
//! for Multi Suite 3.

use crate::metrics::{PairedSummary, format_stability, pooled_latency_p50_p95};
use crate::multi_data::MultiPolicy;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct MultiRunMetrics {
    pub auc_rec_hv: f64,
    pub final_rec_hv: f64,
    pub final_disc_hv: f64,
    pub holdout_rmse: f64,
    pub realized_spend: f64,
    pub unused_budget: f64,
    pub unique_measured: usize,
    pub mean_max_depth: f64,
    pub ttts_fallback_rate: f64,
    pub batch_latencies_ms: Vec<f64>,
    pub ridge_jit_fb: Option<(usize, usize)>,
    pub sample_nonfinite: Option<usize>,
}

fn idx_of(name: &str) -> Option<usize> {
    MultiPolicy::ALL.iter().position(|p| p.name() == name)
}

pub fn print_multi_report(env_rhos: &[f64], results: &BTreeMap<usize, Vec<MultiRunMetrics>>) {
    println!(
        "\n## Multi Suite 3: Semi-Synthetic Cost-Budgeted Replay ({} envs across ρ ∈ {{0, +0.6, −0.6}}, equal 3→96 ladder, 12 × 360 eff-games, 200 deduplicated holdout)\n",
        env_rhos.len()
    );
    println!(
        "| Policy | AUC Rec HV | Δ vs Prod (95% t-CI) | Final Rec HV | Final Disc HV | Holdout RMSE | Spend (Unused) | Unique | MaxD | TTTS FB% | p50/p95 ms | Jit/FB/NF |"
    );
    println!(
        "| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    let base = &results[&0];
    let n_non_base = MultiPolicy::ALL.len().saturating_sub(1).max(1);
    let bonf_alpha = 0.05 / (n_non_base as f64);
    let mut bonf_wins = Vec::new();
    let mut bonf_losses = Vec::new();

    for (pi, &pol) in MultiPolicy::ALL.iter().enumerate() {
        let runs = &results[&pi];
        let auc =
            PairedSummary::from_samples(&runs.iter().map(|r| r.auc_rec_hv).collect::<Vec<_>>());
        let rec =
            PairedSummary::from_samples(&runs.iter().map(|r| r.final_rec_hv).collect::<Vec<_>>());
        let disc =
            PairedSummary::from_samples(&runs.iter().map(|r| r.final_disc_hv).collect::<Vec<_>>());
        let rmse =
            PairedSummary::from_samples(&runs.iter().map(|r| r.holdout_rmse).collect::<Vec<_>>());
        let sp = runs.iter().map(|r| r.realized_spend).sum::<f64>() / (runs.len().max(1) as f64);
        let un = runs.iter().map(|r| r.unused_budget).sum::<f64>() / (runs.len().max(1) as f64);
        let uq =
            runs.iter().map(|r| r.unique_measured as f64).sum::<f64>() / (runs.len().max(1) as f64);
        let md = runs.iter().map(|r| r.mean_max_depth).sum::<f64>() / (runs.len().max(1) as f64);
        let fb_pct = 100.0
            * (runs.iter().map(|r| r.ttts_fallback_rate).sum::<f64>() / (runs.len().max(1) as f64));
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
            "| {} | {:.3} | {} | {:.3} | {:.3} | {:.2} | {:.0} ({:.0}) | {:.0} | {:.0} | {:.1}% | {:.1}/{:.1} | {} |",
            pol.name(),
            auc.mean,
            diff_str,
            rec.mean,
            disc.mean,
            rmse.mean,
            sp,
            un,
            uq,
            md,
            fb_pct,
            p50,
            p95,
            format_stability(ridge_stats, nf_stats),
        );
    }

    println!(
        "\n_Bonferroni family-wise check (`m={n_non_base}`, `α_adj={bonf_alpha:.4}` vs Prod-Faithful):_ {} win(s), {} loss(es){}{}",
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

    println!(
        "\n### Multi Suite 3 Stratified by Objective Correlation ρ (AUC Rec HV Δ vs Prod-Faithful)\n"
    );
    println!("| Policy | ρ = 0.0 | ρ = +0.6 | ρ = −0.6 |");
    println!("| :--- | ---: | ---: | ---: |");
    for (pi, &pol) in MultiPolicy::ALL.iter().enumerate() {
        if pi == 0 {
            continue;
        }
        let runs = &results[&pi];
        let rho_cell = |target_rho: f64| -> String {
            let ds: Vec<f64> = runs
                .iter()
                .zip(base)
                .enumerate()
                .filter(|&(idx, _)| (env_rhos[idx] - target_rho).abs() < 1e-6)
                .map(|(_, (a, b))| a.auc_rec_hv - b.auc_rec_hv)
                .collect();
            let s = PairedSummary::from_samples(&ds);
            format!("{:+.3} ± {:.3}", s.mean, s.ci95)
        };
        println!(
            "| {} | {} | {} | {} |",
            pol.name(),
            rho_cell(0.0),
            rho_cell(0.6),
            rho_cell(-0.6)
        );
    }

    let contrasts = [
        (
            "KB-on − KB-off (G TS 0.75 ep)",
            "Gaussian TS+KB (κ=0.75, ep)",
            "Gaussian TS, KB-off (κ=0.75, ep)",
        ),
        (
            "KB-on − KB-off (G TTTS 1.00 +res)",
            "Gaussian TTTS+KB (κ=1.00, +res)",
            "Gaussian TTTS, KB-off (κ=1.00, +res)",
        ),
        (
            "KB-on − KB-off (t5 TTTS 1.00 +res)",
            "Student-t5 TTTS+KB (κ=1.00, +res)",
            "Student-t5 TTTS, KB-off (κ=1.00, +res)",
        ),
        (
            "G TTTS +20% D-opt − no-floor",
            "Gaussian TTTS+KB (1.00,+res) +20% D-opt",
            "Gaussian TTTS+KB (κ=1.00, +res)",
        ),
        (
            "G TTTS +35% D-opt − no-floor",
            "Gaussian TTTS+KB (1.00,+res) +35% D-opt",
            "Gaussian TTTS+KB (κ=1.00, +res)",
        ),
        (
            "t5 TTTS +20% D-opt − no-floor",
            "Student-t5 TTTS+KB (1.00,+res) +20% D-opt",
            "Student-t5 TTTS+KB (κ=1.00, +res)",
        ),
        (
            "t5 TTTS +35% D-opt − no-floor",
            "Student-t5 TTTS+KB (1.00,+res) +35% D-opt",
            "Student-t5 TTTS+KB (κ=1.00, +res)",
        ),
        (
            "t5 − G (TTTS 1.00 +res)",
            "Student-t5 TTTS+KB (κ=1.00, +res)",
            "Gaussian TTTS+KB (κ=1.00, +res)",
        ),
    ];
    let mut parts = Vec::new();
    for (lbl, a_name, b_name) in contrasts {
        if let (Some(ai), Some(bi)) = (idx_of(a_name), idx_of(b_name)) {
            let ds: Vec<f64> = results[&ai]
                .iter()
                .zip(&results[&bi])
                .map(|(a, b)| a.auc_rec_hv - b.auc_rec_hv)
                .collect();
            let s = PairedSummary::from_samples(&ds);
            parts.push(format!("{lbl}: {:+.3} ± {:.3}", s.mean, s.ci95));
        }
    }
    println!(
        "\n_Key paired AUC contrasts (95% t-CI):_ {}",
        parts.join(" | ")
    );
}
