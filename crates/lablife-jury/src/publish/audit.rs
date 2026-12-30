//! Canonical 120-card audit document builder for `lablife-jury publish-audit`.

use super::{
    PUBLISHED_AUDIT_STUDY_ID, PUBLISHED_PROMPT_COMMIT, ScoringWeightsMap, compute_pooled_stats,
    round2,
};
use crate::clearance::resolve_custom_role_formatting;
use crate::error::{JuryError, JuryResult};
use crate::linguistics::{
    RoleComedicDevice, RoleHumanDomain, RoleOntology, RoleRegister, RoleSyntacticFrame,
    RoleWorldLayer, classify_role_syntactic_frame,
};
use crate::recalibrate::{RecalibratePanelReport, RecalibratePoolEntry, RecalibratePoolFile};
use crate::rescore::{
    Rescore120CardResult, Rescore120Checkpoint, RescoreTargetRole, score_panel_raw10,
};
use crate::role_eval::{
    CriticNotes, PROMPT_V2_RUBRIC_ANCHOR_CARD_IDS, PooledModelStats, RawModelScores10,
    SetFitScoreInput, compute_peer_set_harmony_pts, compute_unified_set_fit_score_100,
    majority_vote,
};
use lablife_core::Power;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditMethodology {
    pub zero_safety_priming: bool,
    pub zero_tautology_or_repetition_priming: bool,
    pub full120_card_deck_context_provided_to_all_juries: bool,
    pub prompt_fnv1a64: String,
    pub prompt_commit: String,
    pub evaluators: Vec<String>,
    pub scoring_weights: ScoringWeightsMap,
    pub rubric_anchor_card_ids: Vec<String>,
    pub model_raw10_stats: PooledModelStats,
    pub pooled_normalization_stats191: PooledModelStats,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditSummary {
    pub total_cards: usize,
    pub top_classics_count: usize,
    pub solid_keepers_count: usize,
    pub borderline_polish_count: usize,
    pub consensus_iterate_count: usize,
    pub newly_surfaced_outside_initial18_count: usize,
    pub initial18_vindicated_in_full_deck_count: usize,
    pub rubric_anchor_count: usize,
    pub blind_evaluated_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditSoftShares {
    pub ontology: BTreeMap<String, f64>,
    pub world_layer: BTreeMap<String, f64>,
    pub register: BTreeMap<String, f64>,
    pub human_domain: BTreeMap<String, f64>,
    pub comedic_device: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct PublishedAuditRow {
    pub deck_rank: usize,
    pub tier: String,
    pub id: String,
    pub blind_code: String,
    pub powers: [Power; 2],
    pub flat_name: String,
    pub print_name: String,
    pub min_clearance_mm: f64,
    pub was_in_initial18_clinic: bool,
    pub is_rubric_anchor: bool,
    pub blind_evaluated: bool,
    pub iterate_votes_out_of4: usize,
    pub iterate_voters: Vec<String>,
    pub deck_composite100: f64,
    pub mean_raw10: f64,
    pub mean_punch10: f64,
    pub mean_appeal10: f64,
    pub raw10: RawModelScores10,
    pub punch10: RawModelScores10,
    pub appeal10: RawModelScores10,
    pub norm100: RawModelScores10,
    pub notes: CriticNotes,
    pub ontology: RoleOntology,
    pub world_layer: RoleWorldLayer,
    pub register: RoleRegister,
    pub human_domain: RoleHumanDomain,
    pub comedic_device: RoleComedicDevice,
    pub inhabitable_agency10: f64,
    pub soft_shares: AuditSoftShares,
    pub syntactic_frame: RoleSyntacticFrame,
    pub non_boundary_clunker_flag: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishedAuditDocument {
    pub study_id: String,
    pub generated_at: String,
    pub methodology: AuditMethodology,
    pub summary: AuditSummary,
    pub newly_surfaced_outside_initial18: Vec<String>,
    pub initial18_vindicated_in_full_deck: Vec<String>,
    pub ranked120: Vec<PublishedAuditRow>,
    pub pooled_model_calibration_stats: PooledModelStats,
    pub calibration_methodology: String,
}

fn vote_shares<T: Copy + Serialize>(votes: &[T; 4]) -> BTreeMap<String, f64> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for v in votes {
        let key = serde_json::to_value(v)
            .ok()
            .and_then(|val| val.as_str().map(str::to_owned))
            .unwrap_or_default();
        *counts.entry(key).or_insert(0) += 1;
    }
    counts
        .into_iter()
        .map(|(k, c)| (k, round2((c as f64) / 4.0)))
        .collect()
}

fn z_to_norm100(score: f64, mean: f64, sd: f64) -> f64 {
    let z = if sd > 1e-9 && sd.is_finite() {
        (score - mean) / sd
    } else {
        0.0
    };
    round2(100.0 / (1.0 + (-(0.55 + 0.92 * z)).exp()))
}

fn derive_tier(score100: f64) -> &'static str {
    if score100 >= 80.0 {
        "top_classic"
    } else if score100 >= 65.0 {
        "solid_keeper"
    } else if score100 >= 50.0 {
        "borderline_polish"
    } else {
        "consensus_iterate"
    }
}

fn resolve_card_for_target<'a>(
    target: &RescoreTargetRole,
    pool_roles: &[RecalibratePoolEntry],
    raw: &'a Rescore120Checkpoint,
) -> JuryResult<&'a Rescore120CardResult> {
    if let Some(card) = raw.cards.get(&target.role_key) {
        return Ok(card);
    }
    let canon_matches: Vec<&RecalibratePoolEntry> = pool_roles
        .iter()
        .filter(|p| {
            p.card_id == target.id && p.is_canonical_original && raw.cards.contains_key(&p.role_key)
        })
        .collect();
    if canon_matches.len() == 1
        && let Some(card) = raw.cards.get(&canon_matches[0].role_key)
    {
        return Ok(card);
    }
    Err(JuryError::InvalidInput(format!(
        "canonical role `{}` missing from raw checkpoint",
        target.role_key
    )))
}

fn extract_existing_audit_meta(existing: Option<&Value>) -> HashMap<String, (String, bool)> {
    let mut map = HashMap::new();
    let Some(arr) = existing
        .and_then(|v| v.get("ranked120"))
        .and_then(Value::as_array)
    else {
        return map;
    };
    for row in arr {
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            let blind_code = row
                .get("blindCode")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let was_init18 = row
                .get("wasInInitial18Clinic")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            map.insert(id.to_owned(), (blind_code, was_init18));
        }
    }
    map
}

pub(super) fn build_published_audit_document(
    raw: &Rescore120Checkpoint,
    report: &RecalibratePanelReport,
    pool: &RecalibratePoolFile,
    targets: &[RescoreTargetRole],
    existing_audit: Option<&Value>,
    generated_at: &str,
) -> JuryResult<PublishedAuditDocument> {
    let all_vecs: Vec<[f64; 5]> = raw
        .cards
        .values()
        .map(|c| {
            let r = score_panel_raw10(&c.panel);
            [r.grok, r.fable, r.astra, r.carbon, r.decision2]
        })
        .collect();
    let pooled_stats = compute_pooled_stats(&all_vecs);

    let mut resolved = Vec::with_capacity(targets.len());
    let mut canon_vecs = Vec::with_capacity(targets.len());
    for t in targets {
        let card = resolve_card_for_target(t, &pool.roles, raw)?;
        let r = score_panel_raw10(&card.panel);
        canon_vecs.push([r.grok, r.fable, r.astra, r.carbon, r.decision2]);
        resolved.push((t, card, r));
    }
    let model_raw10_stats = compute_pooled_stats(&canon_vecs);
    let all_flats: Vec<String> = resolved
        .iter()
        .map(|(_, c, _)| c.flat_name.clone())
        .collect();
    let existing_meta = extract_existing_audit_meta(existing_audit);

    let mut rows = Vec::with_capacity(resolved.len());
    for (idx, (target, card, raw10)) in resolved.iter().enumerate() {
        let panel = &card.panel;
        let ont_votes = [
            panel.fable.ontology,
            panel.astra.ontology,
            panel.carbon.ontology,
            panel.grok.ontology,
        ];
        let wl_votes = [
            panel.fable.world_layer,
            panel.astra.world_layer,
            panel.carbon.world_layer,
            panel.grok.world_layer,
        ];
        let reg_votes = [
            panel.fable.register,
            panel.astra.register,
            panel.carbon.register,
            panel.grok.register,
        ];
        let dom_votes = [
            panel.fable.human_domain,
            panel.astra.human_domain,
            panel.carbon.human_domain,
            panel.grok.human_domain,
        ];
        let dev_votes = [
            panel.fable.comedic_device,
            panel.astra.comedic_device,
            panel.carbon.comedic_device,
            panel.grok.comedic_device,
        ];
        let ontology = majority_vote(&ont_votes);
        let world_layer = majority_vote(&wl_votes);
        let register = majority_vote(&reg_votes);
        let human_domain = majority_vote(&dom_votes);
        let comedic_device = majority_vote(&dev_votes);

        let peers: Vec<String> = all_flats
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != idx)
            .map(|(_, s)| s.clone())
            .collect();
        let harmony = compute_peer_set_harmony_pts(&card.flat_name, world_layer, &peers);
        let agency10 = round2(
            (panel.grok.inhabitable_agency10
                + panel.fable.inhabitable_agency10
                + panel.astra.inhabitable_agency10
                + panel.carbon.inhabitable_agency10
                + (1.0 + 2.25 * (panel.decision2.agency1_to5 - 1.0)))
                / 5.0,
        );
        let deck_composite100 = compute_unified_set_fit_score_100(&SetFitScoreInput {
            flat_name: &card.flat_name,
            raw10: *raw10,
            powers: target.powers,
            inhabitable_agency10: agency10,
            ontology: Some(ontology),
            register: Some(register),
            comedic_device: Some(comedic_device),
            is_canonical_original: true,
            set_harmony_pts: harmony,
            plackett_luce_log_worth: 0.0,
            pooled_stats: Some(pooled_stats),
        });

        let mut iterate_voters = Vec::new();
        for (name, val) in [
            ("grok", raw10.grok),
            ("fable", raw10.fable),
            ("astra", raw10.astra),
            ("carbon", raw10.carbon),
        ] {
            if val < 5.0 {
                iterate_voters.push(name.to_owned());
            }
        }
        let formatted = resolve_custom_role_formatting(&card.print_name)?;
        let (blind_code, was_in_initial18_clinic) = existing_meta
            .get(&target.id)
            .filter(|(bc, _)| !bc.is_empty())
            .cloned()
            .unwrap_or_else(|| (format!("CARD_{:03}", idx + 1), false));
        let is_rubric_anchor = PROMPT_V2_RUBRIC_ANCHOR_CARD_IDS.contains(&target.id.as_str());
        let mean_raw10 =
            round2((raw10.grok + raw10.fable + raw10.astra + raw10.carbon + raw10.decision2) / 5.0);
        let mean_punch10 = round2(
            (panel.grok.labyrinth_wit10
                + panel.fable.labyrinth_wit10
                + panel.astra.labyrinth_wit10
                + panel.carbon.labyrinth_wit10)
                / 4.0,
        );
        let mean_appeal10 = round2(
            (panel.grok.deck_fit_and_appeal10
                + panel.fable.deck_fit_and_appeal10
                + panel.astra.deck_fit_and_appeal10
                + panel.carbon.deck_fit_and_appeal10)
                / 4.0,
        );

        rows.push(PublishedAuditRow {
            deck_rank: 0,
            tier: derive_tier(deck_composite100).to_owned(),
            id: target.id.clone(),
            blind_code,
            powers: target.powers,
            flat_name: card.flat_name.clone(),
            print_name: card.print_name.clone(),
            min_clearance_mm: formatted.min_clearance_mm,
            was_in_initial18_clinic,
            is_rubric_anchor,
            blind_evaluated: !is_rubric_anchor,
            iterate_votes_out_of4: iterate_voters.len(),
            iterate_voters,
            deck_composite100,
            mean_raw10,
            mean_punch10,
            mean_appeal10,
            raw10: *raw10,
            punch10: RawModelScores10 {
                grok: round2(panel.grok.labyrinth_wit10),
                fable: round2(panel.fable.labyrinth_wit10),
                astra: round2(panel.astra.labyrinth_wit10),
                carbon: round2(panel.carbon.labyrinth_wit10),
                decision2: round2(panel.decision2.score10_equiv),
            },
            appeal10: RawModelScores10 {
                grok: round2(panel.grok.deck_fit_and_appeal10),
                fable: round2(panel.fable.deck_fit_and_appeal10),
                astra: round2(panel.astra.deck_fit_and_appeal10),
                carbon: round2(panel.carbon.deck_fit_and_appeal10),
                decision2: round2(panel.decision2.score10_equiv),
            },
            norm100: RawModelScores10 {
                grok: z_to_norm100(raw10.grok, pooled_stats.grok.mean10, pooled_stats.grok.sd10),
                fable: z_to_norm100(
                    raw10.fable,
                    pooled_stats.fable.mean10,
                    pooled_stats.fable.sd10,
                ),
                astra: z_to_norm100(
                    raw10.astra,
                    pooled_stats.astra.mean10,
                    pooled_stats.astra.sd10,
                ),
                carbon: z_to_norm100(
                    raw10.carbon,
                    pooled_stats.carbon.mean10,
                    pooled_stats.carbon.sd10,
                ),
                decision2: z_to_norm100(
                    raw10.decision2,
                    pooled_stats.decision2.mean10,
                    pooled_stats.decision2.sd10,
                ),
            },
            notes: CriticNotes {
                grok: panel.grok.note.clone(),
                fable: panel.fable.note.clone(),
                astra: panel.astra.note.clone(),
                carbon: panel.carbon.note.clone(),
            },
            ontology,
            world_layer,
            register,
            human_domain,
            comedic_device,
            inhabitable_agency10: agency10,
            soft_shares: AuditSoftShares {
                ontology: vote_shares(&ont_votes),
                world_layer: vote_shares(&wl_votes),
                register: vote_shares(&reg_votes),
                human_domain: vote_shares(&dom_votes),
                comedic_device: vote_shares(&dev_votes),
            },
            syntactic_frame: classify_role_syntactic_frame(&card.flat_name),
            non_boundary_clunker_flag: false,
        });
    }

    rows.sort_by(|a, b| {
        b.deck_composite100
            .total_cmp(&a.deck_composite100)
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut top_classics_count = 0usize;
    let mut solid_keepers_count = 0usize;
    let mut borderline_polish_count = 0usize;
    let mut consensus_iterate_count = 0usize;
    let mut rubric_anchor_count = 0usize;
    let mut newly_surfaced = Vec::new();
    let mut vindicated = Vec::new();
    for (rank_idx, row) in rows.iter_mut().enumerate() {
        row.deck_rank = rank_idx + 1;
        if row.is_rubric_anchor {
            rubric_anchor_count += 1;
        }
        match row.tier.as_str() {
            "top_classic" => top_classics_count += 1,
            "solid_keeper" => solid_keepers_count += 1,
            "borderline_polish" => borderline_polish_count += 1,
            _ => consensus_iterate_count += 1,
        }
        if row.tier == "consensus_iterate" && !row.was_in_initial18_clinic {
            newly_surfaced.push(row.id.clone());
        } else if row.tier != "consensus_iterate" && row.was_in_initial18_clinic {
            vindicated.push(row.id.clone());
        }
    }

    Ok(PublishedAuditDocument {
        study_id: PUBLISHED_AUDIT_STUDY_ID.to_owned(),
        generated_at: generated_at.to_owned(),
        methodology: AuditMethodology {
            zero_safety_priming: true,
            zero_tautology_or_repetition_priming: true,
            full120_card_deck_context_provided_to_all_juries: true,
            prompt_fnv1a64: report.prompt_fnv1a64.clone(),
            prompt_commit: PUBLISHED_PROMPT_COMMIT.to_owned(),
            evaluators: vec![
                raw.panel_models.grok.clone(),
                raw.panel_models.fable.clone(),
                raw.panel_models.astra.clone(),
                raw.panel_models.carbon.clone(),
                raw.panel_models.decision2.clone(),
            ],
            scoring_weights: ScoringWeightsMap::prompt_v2(),
            rubric_anchor_card_ids: PROMPT_V2_RUBRIC_ANCHOR_CARD_IDS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            model_raw10_stats,
            pooled_normalization_stats191: pooled_stats,
        },
        summary: AuditSummary {
            total_cards: rows.len(),
            top_classics_count,
            solid_keepers_count,
            borderline_polish_count,
            consensus_iterate_count,
            newly_surfaced_outside_initial18_count: newly_surfaced.len(),
            initial18_vindicated_in_full_deck_count: vindicated.len(),
            rubric_anchor_count,
            blind_evaluated_count: rows.len() - rubric_anchor_count,
        },
        newly_surfaced_outside_initial18: newly_surfaced,
        initial18_vindicated_in_full_deck: vindicated,
        ranked120: rows,
        pooled_model_calibration_stats: pooled_stats,
        calibration_methodology: "prompt-v2-unified-191-loco-lambda-0.25-v1".to_owned(),
    })
}
