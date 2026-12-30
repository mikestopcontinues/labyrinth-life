//! Published 2-human PPI++ calibration study builder for `lablife-jury publish-audit`,
//! foregrounding conservative held-out 90-role LOCO concordance while transparently recording
//! all-120, card-pure 73, and pilot-30 slices.

use super::{PUBLISHED_PPI_STUDY_ID, PUBLISHED_PROMPT_COMMIT, ScoringWeightsMap, round2, round4};
use crate::calibration::HumanRoleRatingsStore;
use crate::recalibrate::{RecalibratePanelReport, RecalibratePoolFile};
use lablife_audience::judge_calibration::{CategoryPpiResidual, OofItemPrediction};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const MIN_PAIR_HUMAN_DIFF: f64 = 0.25;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPpiShiftOut {
    pub category: String,
    pub human_sample_count: usize,
    pub mean_normalized_human1_to5: f64,
    pub mean_model_implied1_to5: f64,
    pub ppi_residual_human_minus_model: f64,
    pub half_width95: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedRaterSummary {
    pub rater_slug: String,
    pub rater_name: String,
    pub ratings_count: usize,
    pub mean_rating1_to5: f64,
    pub sd_rating1_to5: f64,
    pub anchor_offset_vs_group: f64,
    pub model_pairwise_agreement_pct: f64,
    pub all120_model_pairwise_agreement_pct: f64,
    pub favorite_tone: Option<String>,
    pub last_rated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedPpiSummary {
    pub total_ratings_count: usize,
    pub distinct_raters_count: usize,
    pub distinct_roles_rated_count: usize,
    pub shared_anchor_inter_rater_correlation: Option<f64>,
    pub mutual_overlap_count: usize,
    pub mutual_overlap_inter_rater_correlation: Option<f64>,
    pub mutual_overlap_within_ai_pairwise_pct: Option<f64>,
    pub overall_human_model_pairwise_concordance_pct: Option<f64>,
    pub raters: Vec<PublishedRaterSummary>,
    pub ppi_by_register: Vec<CategoryPpiShiftOut>,
    pub ppi_by_ontology: Vec<CategoryPpiShiftOut>,
    pub ppi_by_world_layer: Vec<CategoryPpiShiftOut>,
    pub ppi_by_syntactic_frame: Value,
    pub human_loved_sleepers: Value,
    pub model_overrated_false_positives: Value,
    pub deconfounded_craft_vs_familiarity: Value,
    pub consensus_classics: Value,
    pub consensus_ai_breakthroughs: Value,
    pub unanimous_ai_slop: Value,
    pub cold_reader_blind_spots: Value,
    pub cold_reader_sleepers: Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedPpiDocument {
    pub study_id: String,
    pub generated_at: String,
    pub prompt_fnv1a64: String,
    pub prompt_commit: String,
    pub scoring_weights: ScoringWeightsMap,
    pub selected_lambda: f64,
    pub target_blend_weights: BTreeMap<String, f64>,
    pub all120_loco_concordance_pct: Option<f64>,
    pub held_out90_loco_concordance_pct: Option<f64>,
    pub card_pure73_loco_concordance_pct: Option<f64>,
    pub pilot30_concordance_pct: Option<f64>,
    pub ppi_summary: PublishedPpiSummary,
    pub new_deconfounded_bottom15: Value,
}

fn pairwise_pct(pairs: &[(f64, f64)]) -> Option<f64> {
    let mut wins = 0usize;
    let mut total = 0usize;
    for i in 0..pairs.len() {
        for j in (i + 1)..pairs.len() {
            let dh = pairs[i].0 - pairs[j].0;
            let dp = pairs[i].1 - pairs[j].1;
            if dh.abs() < MIN_PAIR_HUMAN_DIFF || dp.abs() <= 1e-12 {
                continue;
            }
            total += 1;
            if dh * dp > 0.0 {
                wins += 1;
            }
        }
    }
    (total > 0).then(|| round2((wins as f64) * 100.0 / (total as f64)))
}

fn pearson_r(pairs: &[(f64, f64)]) -> Option<f64> {
    if pairs.len() < 2 {
        return None;
    }
    let nf = pairs.len() as f64;
    let xm = pairs.iter().map(|p| p.0).sum::<f64>() / nf;
    let ym = pairs.iter().map(|p| p.1).sum::<f64>() / nf;
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for &(x, y) in pairs {
        let dx = x - xm;
        let dy = y - ym;
        num += dx * dy;
        dx2 += dx * dx;
        dy2 += dy * dy;
    }
    let den = (dx2 * dy2).sqrt();
    (den > 1e-12).then(|| round4((num / den).clamp(-1.0, 1.0)))
}

fn convert_ppi_rows(rows: &[CategoryPpiResidual]) -> Vec<CategoryPpiShiftOut> {
    let mut out: Vec<CategoryPpiShiftOut> = rows
        .iter()
        .map(|r| CategoryPpiShiftOut {
            category: r.category.clone(),
            human_sample_count: r.n_labeled,
            mean_normalized_human1_to5: round2(r.mean_human),
            mean_model_implied1_to5: round2(r.mean_model),
            ppi_residual_human_minus_model: round2(r.residual_human_minus_model),
            half_width95: r
                .ppi_estimate
                .as_ref()
                .map_or(0.0, |est| round2(1.96 * est.se)),
        })
        .collect();
    out.sort_by(|a, b| {
        b.ppi_residual_human_minus_model
            .total_cmp(&a.ppi_residual_human_minus_model)
    });
    out
}

fn existing_summary_field(existing: Option<&Value>, key: &str, default: Value) -> Value {
    existing
        .and_then(|v| v.get("ppiSummary"))
        .and_then(|s| s.get(key))
        .cloned()
        .unwrap_or(default)
}

fn slice_oof_concordance<F>(oof: &[OofItemPrediction], pred: F) -> Option<f64>
where
    F: Fn(&OofItemPrediction) -> bool,
{
    // Rank strictly on fold-invariant standardized `oof_blended_z` (never fold-shifted `oof_rating_pred`).
    let pairs: Vec<(f64, f64)> = oof
        .iter()
        .filter(|p| pred(p))
        .map(|p| (p.human_consensus, p.oof_blended_z))
        .collect();
    pairwise_pct(&pairs)
}

pub(super) fn build_published_ppi_document(
    report: &RecalibratePanelReport,
    ratings: &HumanRoleRatingsStore,
    pool: &RecalibratePoolFile,
    pilot: &RecalibratePoolFile,
    existing_ppi: Option<&Value>,
    generated_at: &str,
) -> PublishedPpiDocument {
    let pilot_role_keys: BTreeSet<&str> = pilot.roles.iter().map(|r| r.role_key.as_str()).collect();
    let pilot_card_ids: BTreeSet<&str> = pilot.roles.iter().map(|r| r.card_id.as_str()).collect();
    let oof = &report.register_report.oof_predictions;

    let all120_loco = slice_oof_concordance(oof, |_| true);
    let held_out90_loco =
        slice_oof_concordance(oof, |p| !pilot_role_keys.contains(p.item_id.as_str()));
    let card_pure73_loco =
        slice_oof_concordance(oof, |p| !pilot_card_ids.contains(p.group_id.as_str()));
    let pilot30_conc = slice_oof_concordance(oof, |p| pilot_role_keys.contains(p.item_id.as_str()));

    let oof_by_role: HashMap<&str, f64> = oof
        .iter()
        .map(|p| (p.item_id.as_str(), p.oof_blended_z))
        .collect();
    let reg_by_role: HashMap<&str, &str> = pool
        .roles
        .iter()
        .filter_map(|r| r.register.as_deref().map(|reg| (r.role_key.as_str(), reg)))
        .collect();

    let all_ratings: Vec<f64> = ratings
        .ratings
        .iter()
        .map(|r| f64::from(r.rating1_to5))
        .collect();
    let group_mean = if all_ratings.is_empty() {
        0.0
    } else {
        all_ratings.iter().sum::<f64>() / (all_ratings.len() as f64)
    };

    let mut by_rater: BTreeMap<String, Vec<&crate::calibration::HumanRoleRatingEntry>> =
        BTreeMap::new();
    let mut by_role_raters: BTreeMap<&str, BTreeMap<&str, f64>> = BTreeMap::new();
    for entry in &ratings.ratings {
        by_rater
            .entry(entry.rater_slug.clone())
            .or_default()
            .push(entry);
        by_role_raters
            .entry(entry.role_key.as_str())
            .or_default()
            .insert(entry.rater_slug.as_str(), f64::from(entry.rating1_to5));
    }

    let rater_keys: Vec<String> = by_rater.keys().cloned().collect();
    let mut mutual_pairs = Vec::new();
    for scores_by_r in by_role_raters.values() {
        if rater_keys.len() >= 2
            && let (Some(&a), Some(&b)) = (
                scores_by_r.get(rater_keys[0].as_str()),
                scores_by_r.get(rater_keys[1].as_str()),
            )
        {
            mutual_pairs.push((a, b));
        }
    }
    let mutual_overlap_inter_rater_correlation = pearson_r(&mutual_pairs);

    let mut raters_out = Vec::with_capacity(by_rater.len());
    for (slug, entries) in by_rater {
        let vals: Vec<f64> = entries.iter().map(|e| f64::from(e.rating1_to5)).collect();
        let nf = vals.len().max(1) as f64;
        let mean = vals.iter().sum::<f64>() / nf;
        let sd = if vals.len() > 1 {
            (vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (nf - 1.0)).sqrt()
        } else {
            0.0
        };
        let held_pairs: Vec<(f64, f64)> = entries
            .iter()
            .filter(|e| !pilot_role_keys.contains(e.role_key.as_str()))
            .filter_map(|e| {
                oof_by_role
                    .get(e.role_key.as_str())
                    .map(|&p| (f64::from(e.rating1_to5), p))
            })
            .collect();
        let all_pairs: Vec<(f64, f64)> = entries
            .iter()
            .filter_map(|e| {
                oof_by_role
                    .get(e.role_key.as_str())
                    .map(|&p| (f64::from(e.rating1_to5), p))
            })
            .collect();
        let mut by_reg: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
        for e in &entries {
            if let Some(&reg) = reg_by_role.get(e.role_key.as_str()) {
                by_reg
                    .entry(reg)
                    .or_default()
                    .push(f64::from(e.rating1_to5));
            }
        }
        let favorite_tone = by_reg
            .into_iter()
            .map(|(reg, rs)| (reg, rs.iter().sum::<f64>() / (rs.len() as f64)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(reg, _)| reg.to_owned());
        let last_rated_at = entries
            .iter()
            .map(|e| e.rated_at.as_str())
            .max()
            .unwrap_or("")
            .to_owned();
        let rater_name = entries
            .first()
            .map_or_else(|| slug.clone(), |e| e.rater_name.clone());

        raters_out.push(PublishedRaterSummary {
            rater_slug: slug,
            rater_name,
            ratings_count: entries.len(),
            mean_rating1_to5: round2(mean),
            sd_rating1_to5: round2(sd),
            anchor_offset_vs_group: round2(mean - group_mean),
            model_pairwise_agreement_pct: pairwise_pct(&held_pairs).unwrap_or(0.0),
            all120_model_pairwise_agreement_pct: pairwise_pct(&all_pairs).unwrap_or(0.0),
            favorite_tone,
            last_rated_at,
        });
    }

    let shared_anchor_inter_rater_correlation = existing_ppi
        .and_then(|v| v.get("ppiSummary"))
        .and_then(|s| s.get("sharedAnchorInterRaterCorrelation"))
        .and_then(Value::as_f64);
    let mutual_overlap_within_ai_pairwise_pct = existing_ppi
        .and_then(|v| v.get("ppiSummary"))
        .and_then(|s| s.get("mutualOverlapWithinAiPairwisePct"))
        .and_then(Value::as_f64);
    let new_deconfounded_bottom15 = existing_ppi
        .and_then(|v| v.get("newDeconfoundedBottom15"))
        .cloned()
        .unwrap_or_else(|| json!([]));

    PublishedPpiDocument {
        study_id: PUBLISHED_PPI_STUDY_ID.to_owned(),
        generated_at: generated_at.to_owned(),
        prompt_fnv1a64: report.prompt_fnv1a64.clone(),
        prompt_commit: PUBLISHED_PROMPT_COMMIT.to_owned(),
        scoring_weights: ScoringWeightsMap::prompt_v2(),
        selected_lambda: report.register_report.selected_lambda,
        target_blend_weights: report.rater_weights.clone(),
        all120_loco_concordance_pct: all120_loco,
        held_out90_loco_concordance_pct: held_out90_loco,
        card_pure73_loco_concordance_pct: card_pure73_loco,
        pilot30_concordance_pct: pilot30_conc,
        ppi_summary: PublishedPpiSummary {
            total_ratings_count: ratings.ratings.len(),
            distinct_raters_count: raters_out.len(),
            distinct_roles_rated_count: by_role_raters.len(),
            shared_anchor_inter_rater_correlation,
            mutual_overlap_count: mutual_pairs.len(),
            mutual_overlap_inter_rater_correlation,
            mutual_overlap_within_ai_pairwise_pct,
            // Conservative held-out 90-role LOCO concordance per Research Critic Condition 1.
            overall_human_model_pairwise_concordance_pct: held_out90_loco,
            raters: raters_out,
            ppi_by_register: convert_ppi_rows(&report.register_report.category_ppi_residuals),
            ppi_by_ontology: convert_ppi_rows(&report.ontology_ppi_residuals),
            ppi_by_world_layer: convert_ppi_rows(&report.world_layer_ppi_residuals),
            ppi_by_syntactic_frame: existing_summary_field(
                existing_ppi,
                "ppiBySyntacticFrame",
                json!([]),
            ),
            human_loved_sleepers: existing_summary_field(
                existing_ppi,
                "humanLovedSleepers",
                json!([]),
            ),
            model_overrated_false_positives: existing_summary_field(
                existing_ppi,
                "modelOverratedFalsePositives",
                json!([]),
            ),
            deconfounded_craft_vs_familiarity: existing_summary_field(
                existing_ppi,
                "deconfoundedCraftVsFamiliarity",
                Value::Null,
            ),
            consensus_classics: existing_summary_field(
                existing_ppi,
                "consensusClassics",
                json!([]),
            ),
            consensus_ai_breakthroughs: existing_summary_field(
                existing_ppi,
                "consensusAiBreakthroughs",
                json!([]),
            ),
            unanimous_ai_slop: existing_summary_field(existing_ppi, "unanimousAiSlop", json!([])),
            cold_reader_blind_spots: existing_summary_field(
                existing_ppi,
                "coldReaderBlindSpots",
                json!([]),
            ),
            cold_reader_sleepers: existing_summary_field(
                existing_ppi,
                "coldReaderSleepers",
                json!([]),
            ),
        },
        new_deconfounded_bottom15,
    }
}
