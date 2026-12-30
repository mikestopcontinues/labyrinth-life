//! Human-readable stdout summary and key-sampling helpers for `lablife-jury recalibrate-panel`.

use super::RecalibratePanelReport;
use lablife_audience::judge_calibration::CategoryPpiResidual;
use std::fmt::Write as _;

const MAX_ERROR_SAMPLE_KEYS: usize = 15;

pub(super) fn sample_keys(keys: &[String]) -> String {
    let shown: Vec<&str> = keys
        .iter()
        .take(MAX_ERROR_SAMPLE_KEYS)
        .map(String::as_str)
        .collect();
    if keys.len() > MAX_ERROR_SAMPLE_KEYS {
        format!(
            "{}, ... (+{} more)",
            shown.join(", "),
            keys.len() - MAX_ERROR_SAMPLE_KEYS
        )
    } else {
        shown.join(", ")
    }
}

fn fmt_opt_pct(v: Option<f64>) -> String {
    v.map_or_else(|| "n/a".to_owned(), |x| format!("{x:.2}%"))
}

fn fmt_opt_num(v: Option<f64>) -> String {
    v.map_or_else(|| "n/a".to_owned(), |x| format!("{x:.4}"))
}

fn append_residual_summary(
    out: &mut String,
    label: &str,
    rows: &[CategoryPpiResidual],
    limit: usize,
) {
    if rows.is_empty() {
        return;
    }
    let mut sorted: Vec<&CategoryPpiResidual> = rows.iter().collect();
    sorted.sort_by(|a, b| {
        b.residual_human_minus_model
            .total_cmp(&a.residual_human_minus_model)
    });
    let _ = writeln!(out, "{label} cross-fit PPI++ residuals (human - model):");
    let slice: Vec<&CategoryPpiResidual> = if sorted.len() > limit * 2 {
        sorted
            .iter()
            .take(limit)
            .chain(sorted.iter().rev().take(limit).rev())
            .copied()
            .collect()
    } else {
        sorted
    };
    for r in slice {
        let _ = writeln!(
            out,
            "  {:<32} n={:>3}/{:<3}  human={:.2}  model={:.2}  resid={:+.2}",
            r.category,
            r.n_labeled,
            r.n_unlabeled,
            r.mean_human,
            r.mean_model,
            r.residual_human_minus_model
        );
    }
}

/// Formats a crisp human-readable stdout summary for `lablife-jury recalibrate-panel`.
#[must_use]
pub fn format_recalibrate_summary(report: &RecalibratePanelReport) -> String {
    let reg = &report.register_report;
    let eq = &report.equal_weight_baseline;
    let cov = &report.coverage;
    let mut out = String::with_capacity(2048);

    let _ = writeln!(
        out,
        "recalibrate-panel ({}, mock={}, align={:?})",
        report.raw_study_id, report.raw_is_mock, report.align_mode
    );
    let _ = writeln!(
        out,
        "Coverage: pool {}/{} present | ratings {}/{} used | {} labeled items across {} card groups | {} extra non-pool cards",
        cov.pool_present_in_raw,
        cov.pool_total_roles,
        cov.matched_ratings_used,
        cov.total_ratings_input,
        reg.n_labeled_items,
        reg.n_groups,
        cov.non_pool_extra_count
    );
    if let (Some(cp), Some(ct)) = (cov.canonical_present_in_raw, cov.canonical_total_roles) {
        let _ = writeln!(out, "Canonical roles present in raw: {cp}/{ct}");
    }
    if !cov.canonical_aliases_used.is_empty() {
        let _ = writeln!(
            out,
            "Canonical spelling aliases resolved: {}",
            cov.canonical_aliases_used.join(", ")
        );
    }
    let _ = writeln!(out, "\nStandalone judge LOCO performance:");
    for (j, jm) in reg.per_judge_metrics.iter().enumerate() {
        let w = reg.full_fit_weights.get(j).copied().unwrap_or(0.0);
        let _ = writeln!(
            out,
            "  {:<24} conc={}  rho={}  tau={}  rmse={:.3}  w={:.3}",
            jm.judge_name,
            fmt_opt_pct(jm.pairwise_concordance_pct),
            fmt_opt_num(jm.spearman_rho),
            fmt_opt_num(jm.kendall_tau_b),
            jm.rmse_on_rating_scale,
            w
        );
    }
    let _ = writeln!(
        out,
        "\nEqual-weight (1/K) LOCO: conc={}  rho={}  rmse={:.3}",
        fmt_opt_pct(eq.loco_overall_concordance_pct),
        fmt_opt_num(eq.loco_spearman_rho),
        eq.loco_rmse
    );
    let _ = writeln!(
        out,
        "Learned simplex LOCO:    conc={}  rho={}  rmse={:.3}  (selected lambda={})",
        fmt_opt_pct(reg.loco_overall_concordance_pct),
        fmt_opt_num(reg.loco_spearman_rho),
        reg.loco_rmse,
        reg.selected_lambda
    );
    if let Some(cmp) = &reg.paired_comparator {
        let ci = cmp.bootstrap_ci95_pct.map_or_else(
            || "n/a".to_owned(),
            |[lo, hi]| format!("[{lo:+.2}%, {hi:+.2}%]"),
        );
        let p_str = cmp
            .bootstrap_p_two_sided
            .map_or_else(|| "n/a".to_owned(), |p| format!("{p:.4}"));
        let _ = writeln!(
            out,
            "Paired delta vs baseline: {} -> {} ({:+.2} pts, 95% CI {ci}, p={p_str}, {} pairs)",
            fmt_opt_pct(cmp.baseline_loco_concordance_pct),
            fmt_opt_pct(cmp.refit_loco_concordance_pct),
            cmp.delta_concordance_pct,
            cmp.n_paired_pairs
        );
    }
    if !reg.loco_per_rater_concordance_pct.is_empty() {
        let parts: Vec<String> = reg
            .loco_per_rater_concordance_pct
            .iter()
            .map(|(k, v)| format!("{k}={v:.2}%"))
            .collect();
        let _ = writeln!(out, "Per-rater LOCO concordance: {}", parts.join(", "));
    }
    out.push('\n');
    append_residual_summary(&mut out, "Register", &reg.category_ppi_residuals, 3);
    append_residual_summary(&mut out, "Ontology", &report.ontology_ppi_residuals, 3);
    append_residual_summary(&mut out, "WorldLayer", &report.world_layer_ppi_residuals, 3);
    if !report.warnings.is_empty() {
        let _ = writeln!(out, "\nWarnings ({}):", report.warnings.len());
        for w in &report.warnings {
            let _ = writeln!(out, "  - {w}");
        }
    }
    out
}
