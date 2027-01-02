//! Thin CLI adapter over `lablife_audience::judge_calibration::try_fit_loco_judge_calibration`
//! wiring `rescore-120` raw frontier scores, `human-role-ratings.json`, `human-role-calibration-pool.json`,
//! and optional canonical `data/roles/base.json` normalization stats without modifying production weights.

mod format;

pub use format::format_recalibrate_summary;
use format::sample_keys;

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
use std::path::{Path, PathBuf};

const EQUAL_WEIGHT_PENALTY: f64 = 1e12;
const EXPECTED_RATER_SLUGS: [&str; 2] = ["mike", "alvaro"];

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
    pub is_canonical_original: bool,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub canonical_aliases_used: Vec<String>,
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

fn active_panel_judge_names(models: &PanelModelIds) -> Vec<String> {
    let mut names = Vec::with_capacity(5);
    if let Some(g) = &models.grok {
        names.push(g.clone());
    }
    names.push(models.fable.clone());
    names.push(models.astra.clone());
    if let Some(c) = &models.carbon {
        names.push(c.clone());
    }
    names.push(models.decision2.clone());
    names
}

fn panel_scores_vec(
    raw10: RawModelScores10,
    models: &PanelModelIds,
    role_key: &str,
) -> JuryResult<Vec<f64>> {
    let mut vals = Vec::with_capacity(5);
    if let Some(name) = &models.grok {
        let g = raw10.grok.ok_or_else(|| {
            JuryError::InvalidInput(format!(
                "role `{role_key}` missing grok score listed in panelModels (`{name}`)"
            ))
        })?;
        vals.push(g);
    }
    vals.push(raw10.fable);
    vals.push(raw10.astra);
    if let Some(name) = &models.carbon {
        let c = raw10.carbon.ok_or_else(|| {
            JuryError::InvalidInput(format!(
                "role `{role_key}` missing carbon score listed in panelModels (`{name}`)"
            ))
        })?;
        vals.push(c);
    }
    vals.push(raw10.decision2);
    Ok(vals)
}

fn compute_descriptive_norm_stats(
    judge_names: &[String],
    rows: &[(String, RawModelScores10)],
    models: &PanelModelIds,
) -> JuryResult<Vec<JudgeNormStat>> {
    let projected: Vec<Vec<f64>> = rows
        .iter()
        .map(|(rk, r)| panel_scores_vec(*r, models, rk))
        .collect::<JuryResult<_>>()?;
    let n = projected.len();
    Ok(judge_names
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
            let mean = projected.iter().map(|r| r[j]).sum::<f64>() / nf;
            let sd = if n > 1 {
                let var = projected.iter().map(|r| (r[j] - mean).powi(2)).sum::<f64>() / (nf - 1.0);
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
        .collect())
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
    let unexpected: Vec<String> = raters
        .iter()
        .filter(|slug| !EXPECTED_RATER_SLUGS.contains(&slug.as_str()))
        .cloned()
        .collect();
    if !unexpected.is_empty() {
        return Err(JuryError::InvalidInput(format!(
            "unexpected raterSlug(s) [{}] (expected subset of {:?})",
            unexpected.join(", "),
            EXPECTED_RATER_SLUGS
        )));
    }
    let mut weights = BTreeMap::new();
    match (raters.contains("mike"), raters.contains("alvaro")) {
        (true, true) => {
            weights.insert("mike".to_owned(), mike_weight);
            weights.insert("alvaro".to_owned(), 1.0 - mike_weight);
        }
        (true, false) => {
            weights.insert("mike".to_owned(), 1.0);
        }
        (false, true) => {
            weights.insert("alvaro".to_owned(), 1.0);
        }
        (false, false) => {}
    }
    Ok(weights)
}

fn build_items_for_taxonomy<F>(
    pool_roles: &[RecalibratePoolEntry],
    raw: &Rescore120Checkpoint,
    category_fn: F,
) -> JuryResult<Vec<JudgeItemScore>>
where
    F: Fn(&RecalibratePoolEntry) -> Option<String>,
{
    pool_roles
        .iter()
        .filter_map(|entry| {
            let card = raw.cards.get(&entry.role_key)?;
            let raw10 = score_panel_raw10(&card.panel);
            Some(
                panel_scores_vec(raw10, &raw.panel_models, &entry.role_key).map(|scores| {
                    JudgeItemScore {
                        item_id: entry.role_key.clone(),
                        group_id: entry.card_id.clone(),
                        scores,
                        category: category_fn(entry),
                        baseline_score: Some(entry.model_composite100),
                    }
                }),
            )
        })
        .collect()
}

struct CanonicalCoverageResult {
    total_roles: Option<usize>,
    present_in_raw: Option<usize>,
    missing_keys: Vec<String>,
    aliases_used: Vec<String>,
    norm_stats: Option<Vec<JudgeNormStat>>,
}

fn resolve_canonical_coverage(
    roles_path: Option<&Path>,
    pool_roles: &[RecalibratePoolEntry],
    raw: &Rescore120Checkpoint,
    judge_names: &[String],
    allow_partial: bool,
    warnings: &mut Vec<String>,
) -> JuryResult<CanonicalCoverageResult> {
    let Some(path) = roles_path else {
        return Ok(CanonicalCoverageResult {
            total_roles: None,
            present_in_raw: None,
            missing_keys: Vec::new(),
            aliases_used: Vec::new(),
            norm_stats: None,
        });
    };
    let (_, targets) = load_rescore_targets_from_base_json(path)?;
    let mut present_rows = Vec::with_capacity(targets.len());
    let mut missing = Vec::new();
    let mut aliases_used = Vec::new();

    for t in &targets {
        if let Some(card) = raw.cards.get(&t.role_key) {
            present_rows.push((t.role_key.clone(), score_panel_raw10(&card.panel)));
            continue;
        }
        // Fallback for canonical spelling splits (e.g. `base-025` `mysogynist` -> `misogynist`):
        // accept a unique pool entry marked `isCanonicalOriginal: true` for the same `cardId`.
        let canon_matches: Vec<&RecalibratePoolEntry> = pool_roles
            .iter()
            .filter(|p| {
                p.card_id == t.id && p.is_canonical_original && raw.cards.contains_key(&p.role_key)
            })
            .collect();
        if canon_matches.len() == 1 {
            let alias_key = &canon_matches[0].role_key;
            if let Some(card) = raw.cards.get(alias_key) {
                present_rows.push((alias_key.clone(), score_panel_raw10(&card.panel)));
                let note = format!("{} -> {alias_key}", t.role_key);
                tracing::warn!(
                    canonical_key = %t.role_key,
                    alias_key = %alias_key,
                    "resolved canonical role via unique isCanonicalOriginal pool alias"
                );
                aliases_used.push(note);
                continue;
            }
        }
        missing.push(t.role_key.clone());
    }

    if !aliases_used.is_empty() {
        warnings.push(format!(
            "Resolved {} canonical role spelling alias(es) via unique isCanonicalOriginal pool entry: [{}]",
            aliases_used.len(),
            sample_keys(&aliases_used),
        ));
    }
    if !missing.is_empty() {
        if !allow_partial {
            return Err(JuryError::InvalidInput(format!(
                "raw rescore is missing {} of {} canonical role(s) from `{}` [{}]; finish rescore-120 or pass --allow-partial",
                missing.len(),
                targets.len(),
                path.display(),
                sample_keys(&missing),
            )));
        }
        warnings.push(format!(
            "{} of {} canonical roles missing from raw checkpoint [{}]",
            missing.len(),
            targets.len(),
            sample_keys(&missing),
        ));
    }

    Ok(CanonicalCoverageResult {
        total_roles: Some(targets.len()),
        present_in_raw: Some(present_rows.len()),
        missing_keys: missing,
        aliases_used,
        norm_stats: Some(compute_descriptive_norm_stats(
            judge_names,
            &present_rows,
            &raw.panel_models,
        )?),
    })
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
    let judge_names = active_panel_judge_names(&raw.panel_models);

    let register_items = build_items_for_taxonomy(&pool.roles, &raw, |e| e.register.clone())?;
    let ontology_items = build_items_for_taxonomy(&pool.roles, &raw, |e| e.ontology.clone())?;
    let world_layer_items = build_items_for_taxonomy(&pool.roles, &raw, |e| e.world_layer.clone())?;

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

    let all_rows: Vec<(String, RawModelScores10)> = raw
        .cards
        .iter()
        .map(|(rk, c)| (rk.clone(), score_panel_raw10(&c.panel)))
        .collect();
    let all_scored_norm_stats =
        compute_descriptive_norm_stats(&judge_names, &all_rows, &raw.panel_models)?;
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

    let canon = resolve_canonical_coverage(
        input.roles_path.as_deref(),
        &pool.roles,
        &raw,
        &judge_names,
        input.allow_partial,
        &mut warnings,
    )?;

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
            canonical_total_roles: canon.total_roles,
            canonical_present_in_raw: canon.present_in_raw,
            canonical_missing_role_keys: canon.missing_keys,
            canonical_aliases_used: canon.aliases_used,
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
        canonical_120_norm_stats: canon.norm_stats,
        warnings,
    };
    write_json_atomically(&input.out_path, &report)?;
    Ok(report)
}
