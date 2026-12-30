//! Thin CLI adapter over `lablife_audience::judge_calibration::try_fit_loco_judge_calibration`
//! wiring `rescore-120` raw frontier scores, `human-role-ratings.json`, `human-role-calibration-pool.json`,
//! and optional canonical `data/roles/base.json` normalization stats without modifying production weights.

use crate::calibration::HumanRoleRatingsStore;
use crate::error::{JuryError, JuryResult};
use crate::rescore::{
    Rescore120Checkpoint, load_rescore_targets_from_base_json, score_panel_raw10,
};
use crate::role_eval::{PanelModelIds, RawModelScores10, write_json_atomically};
use clap::ValueEnum;
use jiff::Timestamp;
use lablife_audience::judge_calibration::{
    CategoryPpiResidual, HumanRaterLabel, JudgeCalibrationConfig, JudgeCalibrationReport,
    JudgeItemScore, JudgeNormStat, RaterAlignMode, try_fit_loco_judge_calibration,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const EQUAL_WEIGHT_PENALTY: f64 = 1e12;
const MAX_ERROR_SAMPLE_KEYS: usize = 15;

/// CLI selector mapping cleanly onto `lablife_audience::judge_calibration::RaterAlignMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RecalibrateAlignArg {
    MeanOffset,
    ZScore,
    None,
}

impl From<RecalibrateAlignArg> for RaterAlignMode {
    fn from(value: RecalibrateAlignArg) -> Self {
        match value {
            RecalibrateAlignArg::MeanOffset => Self::MeanOffset,
            RecalibrateAlignArg::ZScore => Self::ZScore,
            RecalibrateAlignArg::None => Self::None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RecalibratePanelInput {
    pub raw_path: PathBuf,
    pub ratings_path: PathBuf,
    pub pool_path: PathBuf,
    pub roles_path: Option<PathBuf>,
    pub out_path: PathBuf,
    pub alignment: RecalibrateAlignArg,
    pub mike_weight: f64,
    pub allow_partial: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecalibratePoolEntry {
    pub role_key: String,
    pub card_id: String,
    pub model_composite100: f64,
    #[serde(default)]
    pub register: Option<String>,
    #[serde(default)]
    pub ontology: Option<String>,
    #[serde(default)]
    pub world_layer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecalibratePoolFile {
    #[serde(default)]
    pub pool_id: String,
    pub roles: Vec<RecalibratePoolEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqualWeightBaselineSummary {
    pub penalty_lambda: f64,
    pub loco_overall_concordance_pct: Option<f64>,
    pub loco_spearman_rho: Option<f64>,
    pub loco_kendall_tau_b: Option<f64>,
    pub loco_rmse: f64,
    pub loco_n_pairs: usize,
    pub weights: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelCoverageSummary {
    pub pool_total_roles: usize,
    pub pool_present_in_raw: usize,
    pub missing_pool_role_keys: Vec<String>,
    pub total_ratings_input: usize,
    pub matched_ratings_used: usize,
    pub missing_rated_role_keys: Vec<String>,
    pub unmatched_rating_role_keys: Vec<String>,
    pub raw_total_cards: usize,
    pub non_pool_extra_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_total_roles: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_present_in_raw: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub canonical_missing_role_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecalibratePanelReport {
    pub generated_at: String,
    pub raw_study_id: String,
    pub raw_is_mock: bool,
    pub raw10_formula: String,
    pub prompt_fnv1a64: String,
    pub pool_id: String,
    pub align_mode: RaterAlignMode,
    pub rater_weights: BTreeMap<String, f64>,
    pub panel_models: PanelModelIds,
    pub coverage: PanelCoverageSummary,
    pub equal_weight_baseline: EqualWeightBaselineSummary,
    pub register_report: JudgeCalibrationReport,
    pub ontology_ppi_residuals: Vec<CategoryPpiResidual>,
    pub world_layer_ppi_residuals: Vec<CategoryPpiResidual>,
    pub all_scored_norm_stats: Vec<JudgeNormStat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_120_norm_stats: Option<Vec<JudgeNormStat>>,
    pub warnings: Vec<String>,
}

fn read_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> JuryResult<T> {
    let raw = std::fs::read_to_string(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(serde_json::from_str(&raw)?)
}

fn sample_keys(keys: &[String]) -> String {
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

fn compute_descriptive_norm_stats(
    judge_names: &[String],
    rows: &[RawModelScores10],
) -> Vec<JudgeNormStat> {
    let extract = |r: &RawModelScores10, idx: usize| -> f64 {
        match idx {
            0 => r.grok,
            1 => r.fable,
            2 => r.astra,
            3 => r.carbon,
            _ => r.decision2,
        }
    };
    let n = rows.len();
    judge_names
        .iter()
        .enumerate()
        .map(|(j, name)| {
            if n == 0 {
                return JudgeNormStat {
                    judge_name: name.clone(),
                    mean: 0.0,
                    sd: 0.0,
                    n_items: 0,
                };
            }
            let nf = n as f64;
            let mean = rows.iter().map(|r| extract(r, j)).sum::<f64>() / nf;
            let sd = if n > 1 {
                let var = rows
                    .iter()
                    .map(|r| (extract(r, j) - mean).powi(2))
                    .sum::<f64>()
                    / (nf - 1.0);
                var.sqrt()
            } else {
                0.0
            };
            JudgeNormStat {
                judge_name: name.clone(),
                mean: (mean * 10_000.0).round() / 10_000.0,
                sd: (sd * 10_000.0).round() / 10_000.0,
                n_items: n,
            }
        })
        .collect()
}

fn build_rater_weights(
    raters: &BTreeSet<String>,
    mike_weight: f64,
) -> JuryResult<BTreeMap<String, f64>> {
    if !mike_weight.is_finite() || !(0.0..=1.0).contains(&mike_weight) {
        return Err(JuryError::InvalidInput(format!(
            "--mike-weight must be finite and within [0.0, 1.0], got {mike_weight}"
        )));
    }
    let mut weights = BTreeMap::new();
    if raters.len() <= 1 {
        for r in raters {
            weights.insert(r.clone(), 1.0);
        }
        return Ok(weights);
    }
    if raters.contains("mike") {
        let others = (raters.len() - 1) as f64;
        let other_w = (1.0 - mike_weight) / others;
        for r in raters {
            let w = if r == "mike" { mike_weight } else { other_w };
            weights.insert(r.clone(), w);
        }
    } else {
        let eq = 1.0 / (raters.len() as f64);
        for r in raters {
            weights.insert(r.clone(), eq);
        }
    }
    Ok(weights)
}

fn panel_scores_vec(raw10: RawModelScores10) -> Vec<f64> {
    vec![
        raw10.grok,
        raw10.fable,
        raw10.astra,
        raw10.carbon,
        raw10.decision2,
    ]
}

fn build_items_for_taxonomy<F>(
    pool_roles: &[RecalibratePoolEntry],
    raw: &Rescore120Checkpoint,
    category_fn: F,
) -> Vec<JudgeItemScore>
where
    F: Fn(&RecalibratePoolEntry) -> Option<String>,
{
    pool_roles
        .iter()
        .filter_map(|entry| {
            let card = raw.cards.get(&entry.role_key)?;
            let raw10 = score_panel_raw10(&card.panel);
            Some(JudgeItemScore {
                item_id: entry.role_key.clone(),
                group_id: entry.card_id.clone(),
                scores: panel_scores_vec(raw10),
                category: category_fn(entry),
                baseline_score: Some(entry.model_composite100),
            })
        })
        .collect()
}

/// Runs the thin `recalibrate-panel` workflow entirely through `lablife_audience::judge_calibration`
/// and writes the full diagnostic report atomically to `input.out_path`.
pub fn run_recalibrate_panel(input: &RecalibratePanelInput) -> JuryResult<RecalibratePanelReport> {
    let raw: Rescore120Checkpoint = read_json_file(&input.raw_path)?;
    let ratings_store: HumanRoleRatingsStore = read_json_file(&input.ratings_path)?;
    let pool: RecalibratePoolFile = read_json_file(&input.pool_path)?;

    let pool_keys: BTreeSet<&str> = pool.roles.iter().map(|r| r.role_key.as_str()).collect();
    let missing_pool_role_keys: Vec<String> = pool
        .roles
        .iter()
        .filter(|r| !raw.cards.contains_key(&r.role_key))
        .map(|r| r.role_key.clone())
        .collect();

    let mut labels = Vec::with_capacity(ratings_store.ratings.len());
    let mut active_raters = BTreeSet::new();
    let mut missing_rated_set = BTreeSet::new();
    let mut unmatched_set = BTreeSet::new();
    for entry in &ratings_store.ratings {
        if !pool_keys.contains(entry.role_key.as_str()) {
            unmatched_set.insert(entry.role_key.clone());
            continue;
        }
        if !raw.cards.contains_key(&entry.role_key) {
            missing_rated_set.insert(entry.role_key.clone());
            continue;
        }
        active_raters.insert(entry.rater_slug.clone());
        labels.push(HumanRaterLabel {
            item_id: entry.role_key.clone(),
            rater_id: entry.rater_slug.clone(),
            rating: f64::from(entry.rating1_to5),
        });
    }
    let missing_rated_role_keys: Vec<String> = missing_rated_set.into_iter().collect();
    let unmatched_rating_role_keys: Vec<String> = unmatched_set.into_iter().collect();

    if !input.allow_partial
        && (!missing_rated_role_keys.is_empty() || !unmatched_rating_role_keys.is_empty())
    {
        return Err(JuryError::InvalidInput(format!(
            "raw rescore `{}` is missing {} rated pool role(s) [{}] and {} rating(s) are absent from pool [{}]; finish rescore-120 or pass --allow-partial",
            input.raw_path.display(),
            missing_rated_role_keys.len(),
            sample_keys(&missing_rated_role_keys),
            unmatched_rating_role_keys.len(),
            sample_keys(&unmatched_rating_role_keys),
        )));
    }

    let rater_weights = build_rater_weights(&active_raters, input.mike_weight)?;
    let align_mode: RaterAlignMode = input.alignment.into();
    let judge_names = vec![
        raw.panel_models.grok.clone(),
        raw.panel_models.fable.clone(),
        raw.panel_models.astra.clone(),
        raw.panel_models.carbon.clone(),
        raw.panel_models.decision2.clone(),
    ];

    let register_items = build_items_for_taxonomy(&pool.roles, &raw, |e| e.register.clone());
    let ontology_items = build_items_for_taxonomy(&pool.roles, &raw, |e| e.ontology.clone());
    let world_layer_items = build_items_for_taxonomy(&pool.roles, &raw, |e| e.world_layer.clone());

    let primary_cfg = JudgeCalibrationConfig {
        rater_weights: rater_weights.clone(),
        align_mode,
        ..JudgeCalibrationConfig::default()
    };
    let eq_cfg = JudgeCalibrationConfig {
        lambda_grid: vec![EQUAL_WEIGHT_PENALTY],
        bootstrap_draws: 0,
        ..primary_cfg.clone()
    };
    let diag_cfg = JudgeCalibrationConfig {
        bootstrap_draws: 0,
        ..primary_cfg.clone()
    };

    let register_report =
        try_fit_loco_judge_calibration(&judge_names, &register_items, &labels, &primary_cfg)?;
    let eq_report =
        try_fit_loco_judge_calibration(&judge_names, &register_items, &labels, &eq_cfg)?;
    let ontology_report =
        try_fit_loco_judge_calibration(&judge_names, &ontology_items, &labels, &diag_cfg)?;
    let world_layer_report =
        try_fit_loco_judge_calibration(&judge_names, &world_layer_items, &labels, &diag_cfg)?;

    let all_rows: Vec<RawModelScores10> = raw
        .cards
        .values()
        .map(|c| score_panel_raw10(&c.panel))
        .collect();
    let all_scored_norm_stats = compute_descriptive_norm_stats(&judge_names, &all_rows);
    let non_pool_extra_count = raw
        .cards
        .keys()
        .filter(|k| !pool_keys.contains(k.as_str()))
        .count();

    let mut warnings = register_report.warnings.clone();
    if !missing_pool_role_keys.is_empty() {
        warnings.push(format!(
            "{} of {} pool roles missing from raw checkpoint [{}]",
            missing_pool_role_keys.len(),
            pool.roles.len(),
            sample_keys(&missing_pool_role_keys),
        ));
    }
    if !unmatched_rating_role_keys.is_empty() {
        warnings.push(format!(
            "{} rating roleKey(s) absent from pool JSON [{}]",
            unmatched_rating_role_keys.len(),
            sample_keys(&unmatched_rating_role_keys),
        ));
    }

    let (
        canonical_total_roles,
        canonical_present_in_raw,
        canonical_missing_role_keys,
        canonical_120_norm_stats,
    ) = if let Some(roles_path) = &input.roles_path {
        let (_, targets) = load_rescore_targets_from_base_json(roles_path)?;
        let mut present_rows = Vec::with_capacity(targets.len());
        let mut missing = Vec::new();
        for t in &targets {
            if let Some(card) = raw.cards.get(&t.role_key) {
                present_rows.push(score_panel_raw10(&card.panel));
            } else {
                missing.push(t.role_key.clone());
            }
        }
        if !missing.is_empty() {
            warnings.push(format!(
                "{} of {} canonical roles missing from raw checkpoint [{}]",
                missing.len(),
                targets.len(),
                sample_keys(&missing),
            ));
        }
        (
            Some(targets.len()),
            Some(present_rows.len()),
            missing,
            Some(compute_descriptive_norm_stats(&judge_names, &present_rows)),
        )
    } else {
        (None, None, Vec::new(), None)
    };

    let report = RecalibratePanelReport {
        generated_at: Timestamp::now().to_string(),
        raw_study_id: raw.study_id,
        raw_is_mock: raw.is_mock,
        raw10_formula: raw.raw10_formula,
        prompt_fnv1a64: raw.prompt_fnv1a64,
        pool_id: pool.pool_id,
        align_mode,
        rater_weights,
        panel_models: raw.panel_models,
        coverage: PanelCoverageSummary {
            pool_total_roles: pool.roles.len(),
            pool_present_in_raw: register_items.len(),
            missing_pool_role_keys,
            total_ratings_input: ratings_store.ratings.len(),
            matched_ratings_used: labels.len(),
            missing_rated_role_keys,
            unmatched_rating_role_keys,
            raw_total_cards: raw.cards.len(),
            non_pool_extra_count,
            canonical_total_roles,
            canonical_present_in_raw,
            canonical_missing_role_keys,
        },
        equal_weight_baseline: EqualWeightBaselineSummary {
            penalty_lambda: EQUAL_WEIGHT_PENALTY,
            loco_overall_concordance_pct: eq_report.loco_overall_concordance_pct,
            loco_spearman_rho: eq_report.loco_spearman_rho,
            loco_kendall_tau_b: eq_report.loco_kendall_tau_b,
            loco_rmse: eq_report.loco_rmse,
            loco_n_pairs: eq_report.loco_n_pairs,
            weights: eq_report.full_fit_weights,
        },
        register_report,
        ontology_ppi_residuals: ontology_report.category_ppi_residuals,
        world_layer_ppi_residuals: world_layer_report.category_ppi_residuals,
        all_scored_norm_stats,
        canonical_120_norm_stats,
        warnings,
    };
    write_json_atomically(&input.out_path, &report)?;
    Ok(report)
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
