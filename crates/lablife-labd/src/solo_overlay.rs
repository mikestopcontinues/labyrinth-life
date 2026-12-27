//! Typed `serde` parser for real Solo audience calibration studies (`solo-cqr-v3-calibration.json`,
//! `solo-cqr-v2-calibration.json`, legacy Phase 1/1.5 studies) plus `commonAxes` chip extraction.

use crate::config::{LabdConfig, read_json_with_stat, safe_resolve};
use crate::solo_overlay_types::{LegacyAudienceStudyFile, SoloCqrCalibrationFile};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::PathBuf;

pub struct SoloAudienceOverlay {
    pub study_label: Option<String>,
    pub by_archetype: Value,
    pub by_variant: Value,
    pub wave_best_bgg: HashMap<String, HashMap<String, f64>>,
    pub calibration: Value,
}

impl SoloAudienceOverlay {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            study_label: None,
            by_archetype: json!({}),
            by_variant: json!({}),
            wave_best_bgg: HashMap::new(),
            calibration: Value::Null,
        }
    }
}

fn infer_archetype_from_engine_label(label: &str) -> String {
    let prefix = label.split('/').next().unwrap_or(label);
    match prefix {
        "usurpers-wake" | "wake-final" | "w3-wake" | "w35-wake" | "w3-rival" | "w35-rival"
        | "v6-rival" | "v6-wake" | "w4-rival" | "w4-wake" | "w45-rival" | "w45-wake"
        | "w5-rival" | "w5-wake" | "w55-rival" | "w55-wake" | "v7-rival" | "v7-wake" => {
            "usurpers-wake"
        }
        "other-you" | "the-other-you" | "other-final" | "w3-orbit" | "w35-orbit" | "v6-orbit"
        | "w4-orbit" | "w45-orbit" | "w5-orbit" | "w55-orbit" | "v7-orbit" => "the-other-you",
        "devils-arith" | "devils-arithmetic" | "devil-final" | "w3-devil" | "w35-devil"
        | "v6-devil" | "w4-devil" | "w45-devil" | "w5-devil" | "w55-devil" | "v7-devil" => {
            "devils-arithmetic"
        }
        "shadow-hunt" | "shadow-final" | "w3-shadow" | "w35-shadow" | "v6-shadow"
        | "w4-shadow" | "w45-shadow" | "w5-shadow" | "w55-shadow" | "v7-shadow" => "shadow-hunt",
        "patron-tour" | "w3-patron" | "w35-patron" | "v6-patron" | "w4-patron" | "w45-patron"
        | "w5-patron" | "w55-patron" | "v7-patron" | "w4-sleepwalk" => "patron-tour",
        "ferryman" | "the-ferryman" => "the-ferryman",
        "no-honor" | "no-honor-among-thieves" | "w4-heist" | "w45-heist" | "w5-heist"
        | "w55-heist" | "v7-heist" => "no-honor-among-thieves",
        other => other,
    }
    .to_owned()
}

fn build_cqr_overlay(doc: SoloCqrCalibrationFile) -> SoloAudienceOverlay {
    let mut by_archetype: Map<String, Value> = Map::new();
    let mut by_variant: Map<String, Value> = Map::new();
    let mut archetype_by_label: HashMap<String, String> = HashMap::new();
    let mut wave2_enhanced_by_label: HashMap<String, bool> = HashMap::new();

    for row in &doc.all23_phase2_quant_v2 {
        archetype_by_label.insert(row.label.clone(), row.archetype.clone());
        wave2_enhanced_by_label.insert(row.label.clone(), row.wave2_enhanced);
        let entry = json!({
            "archetype": row.archetype,
            "variantId": row.label,
            "unifiedSoloBgg": row.solo_cqr_v2.point_bgg,
            "quantSoloCqrBgg": row.solo_cqr_v2.point_bgg,
            "quantCqr80": row.solo_cqr_v2.ci80,
            "unified1PApprovalPct": row.poll.p_rec_plus * 100.0,
            "topChoiceSharePct": row.poll.p_best * 100.0,
            "pollBestPct": row.poll.p_best * 100.0,
            "avatarRecPlusPct": null,
            "avatarBouncePct": null,
            "mechDeltaBgg": row.mech_health.mech_delta_bgg,
            "isFinalistUnified": false,
            "isWave2Enhanced": row.wave2_enhanced,
            "byCohort": {},
            "wave2": null,
        });
        let prev_bgg = by_archetype
            .get(&row.archetype)
            .and_then(|v| v.get("unifiedSoloBgg"))
            .and_then(Value::as_f64);
        if prev_bgg.is_none_or(|b| row.solo_cqr_v2.point_bgg > b) {
            by_archetype.insert(row.archetype.clone(), entry.clone());
        }
        by_variant.insert(row.label.clone(), entry);
    }

    let wave_summaries = doc
        .v6_neural_evaluation_summary
        .iter()
        .chain(&doc.wave4_evaluation_summary)
        .chain(&doc.wave45_evaluation_summary)
        .chain(&doc.wave5_evaluation_summary)
        .chain(&doc.wave55_evaluation_summary)
        .chain(&doc.v7_neural_evaluation_summary);

    for eval_row in wave_summaries {
        let existing = by_variant.get(&eval_row.label);
        let arch = existing
            .and_then(|v| v.get("archetype").and_then(Value::as_str))
            .unwrap_or(eval_row.archetype.as_str());
        let upgraded = json!({
            "archetype": arch,
            "variantId": eval_row.label,
            "unifiedSoloBgg": eval_row.unified_solo_bgg_v3,
            "quantSoloCqrBgg": eval_row.quant_solo_cqr_v3_bgg,
            "quantCqr80": eval_row.ci80,
            "unified1PApprovalPct": existing.and_then(|v| v.get("unified1PApprovalPct")).and_then(Value::as_f64).unwrap_or(0.0),
            "topChoiceSharePct": existing.and_then(|v| v.get("topChoiceSharePct")).and_then(Value::as_f64).unwrap_or(0.0),
            "pollBestPct": existing.and_then(|v| v.get("pollBestPct")).cloned().unwrap_or(Value::Null),
            "avatarRecPlusPct": existing.and_then(|v| v.get("avatarRecPlusPct")).cloned().unwrap_or(Value::Null),
            "avatarBouncePct": existing.and_then(|v| v.get("avatarBouncePct")).cloned().unwrap_or(Value::Null),
            "mechDeltaBgg": existing.and_then(|v| v.get("mechDeltaBgg")).cloned().unwrap_or(Value::Null),
            "isFinalistUnified": existing.and_then(|v| v.get("isFinalistUnified")).and_then(Value::as_bool).unwrap_or(false),
            "isWave2Enhanced": existing.and_then(|v| v.get("isWave2Enhanced")).and_then(Value::as_bool).unwrap_or(true),
            "r10PolicyUndertrained": eval_row.r10_policy_undertrained,
            "r10Note": eval_row.r10_note,
            "byCohort": existing.and_then(|v| v.get("byCohort")).cloned().unwrap_or_else(|| json!({})),
            "wave2": existing.and_then(|v| v.get("wave2")).cloned().unwrap_or(Value::Null),
        });
        by_variant.insert(eval_row.label.clone(), upgraded);
    }

    let mut finalists: Vec<(f64, String, Value)> = Vec::new();
    for fin in &doc.finalist_unified_summary {
        let archetype = archetype_by_label
            .get(&fin.engine_label)
            .cloned()
            .unwrap_or_else(|| infer_archetype_from_engine_label(&fin.engine_label));
        let base = &fin.current_baseline;
        let w2 = &fin.wave2_zero_component_enhanced;
        let is_already_w2 = wave2_enhanced_by_label
            .get(&fin.engine_label)
            .copied()
            .unwrap_or(false);
        let active = if is_already_w2 { w2 } else { base };

        let mut cohorts = Map::new();
        for (ck, &score) in &base.by_shared_box_cohort_d1_to_5 {
            cohorts.insert(ck.clone(), json!({ "score1To5": score, "actionApp": 0.0 }));
        }
        let wave2 = json!({
            "unifiedSoloBgg": w2.unified_solo_bgg_v2,
            "unifiedCi80": w2.unified_ci80,
            "poll1PRecPlusPct": w2.poll_1p_rec_plus * 100.0,
            "avatarRecPlusPct": w2.avatar_rec_plus * 100.0,
            "avatarBouncePct": w2.avatar_bounce * 100.0,
            "structuralLiftBgg": fin.wave2_structural_lift_bgg,
            "avatarLiftBgg": fin.wave2_avatar_lift_bgg,
            "byCohortD1To5": w2.by_shared_box_cohort_d1_to_5,
        });
        let unified_entry = json!({
            "archetype": archetype,
            "variantId": fin.engine_label,
            "unifiedSoloBgg": active.unified_solo_bgg_v2,
            "baselineSoloBgg": base.unified_solo_bgg_v2,
            "quantSoloCqrBgg": active.quant_solo_cqr_v2_bgg,
            "quantCqr80": active.unified_ci80,
            "unified1PApprovalPct": active.poll_1p_rec_plus * 100.0,
            "topChoiceSharePct": active.poll_1p_best * 100.0,
            "pollBestPct": active.poll_1p_best * 100.0,
            "avatarRecPlusPct": active.avatar_rec_plus * 100.0,
            "avatarBouncePct": active.avatar_bounce * 100.0,
            "mechDeltaBgg": active.mech_delta_bgg,
            "isFinalistUnified": true,
            "isWave2Enhanced": is_already_w2,
            "byCohort": Value::Object(cohorts),
            "wave2": wave2,
        });
        by_variant.insert(fin.engine_label.clone(), unified_entry.clone());
        by_archetype.insert(archetype.clone(), unified_entry);

        finalists.push((
            w2.unified_solo_bgg_v2,
            fin.engine_label.clone(),
            json!({
                "modePrefix": fin.mode_prefix,
                "engineLabel": fin.engine_label,
                "archetype": archetype,
                "baselineBgg": base.unified_solo_bgg_v2,
                "baselineCi80": base.unified_ci80,
                "baselineRecPlusPct": base.poll_1p_rec_plus * 100.0,
                "baselineAvatarRecPct": base.avatar_rec_plus * 100.0,
                "wave2Bgg": w2.unified_solo_bgg_v2,
                "wave2Ci80": w2.unified_ci80,
                "wave2RecPlusPct": w2.poll_1p_rec_plus * 100.0,
                "wave2AvatarRecPct": w2.avatar_rec_plus * 100.0,
                "liftBgg": fin.wave2_structural_lift_bgg,
                "avatarLiftBgg": fin.wave2_avatar_lift_bgg,
            }),
        ));
    }
    finalists.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let finalists_json: Vec<Value> = finalists.into_iter().map(|(_, _, v)| v).collect();

    let mut wave_best_bgg: HashMap<String, HashMap<String, f64>> = HashMap::new();
    if let Some(traj) = doc.multi_wave_trajectory {
        for (arch, pts) in traj.per_archetype_convergence {
            let mut by_wave = HashMap::new();
            for pt in pts {
                by_wave.insert(pt.dataset_key, pt.best_unified_est_bgg_v2);
            }
            wave_best_bgg.insert(arch, by_wave);
        }
    }

    let bt_leaderboard = doc
        .pairwise_bradley_terry_tournament
        .map_or_else(Vec::new, |t| t.leaderboard);
    let mut portfolio_packages = doc.multi_mode_portfolio_analysis;
    portfolio_packages.sort_by(|a, b| {
        b.portfolio_1p_solo_bgg_v3
            .total_cmp(&a.portfolio_1p_solo_bgg_v3)
    });

    let sb_r = &doc.validation_summary.rating_and_split_conformal_slices.shared_boxes_2p_plus;
    let sb_p = &doc.validation_summary.poll_rec_plus_slices.shared_boxes_2p_plus;
    let loocv = &doc.empirical_decision2_benchmark_anchor.loocv_metrics;
    let hype = &doc.hype_immunity_negative_control_audit;

    let study_label = if doc.schema_version.starts_with("solo-cqr-v3") {
        "SoloCQR v3"
    } else {
        "SoloCQR v2"
    }
    .to_owned();

    let calibration = json!({
        "schemaVersion": doc.schema_version,
        "sharedBoxValidation": {
            "n": sb_r.n,
            "r2": sb_r.r2,
            "mae": sb_r.mae,
            "coverage80": sb_r.weighted_coverage80,
            "coverage90": sb_r.weighted_coverage90,
        },
        "pollValidation": {
            "n": sb_p.n,
            "mae": sb_p.mae,
            "spearmanRho": sb_p.spearman_rho,
            "simplexViolations": doc.validation_summary.simplex_violations,
        },
        "benchmarkAnchor": {
            "n": loocv.n,
            "r2": loocv.r2,
            "mae": loocv.mae,
            "pearsonR": loocv.pearson_r,
            "spearmanRho": loocv.spearman_rho,
        },
        "hypeAudit": {
            "neutralBgg": hype.neutral_strip91_calibrated_bgg,
            "hypedBgg": hype.hyped_strip91_calibrated_bgg,
            "hypeDeltaBgg": hype.hype_inflation_bgg_delta,
            "belowAllFinalists": hype.both_strictly_below_all_finalists,
        },
        "finalists": finalists_json,
        "btLeaderboard": bt_leaderboard,
        "portfolioPackages": portfolio_packages,
    });

    SoloAudienceOverlay {
        study_label: Some(study_label),
        by_archetype: Value::Object(by_archetype),
        by_variant: Value::Object(by_variant),
        wave_best_bgg,
        calibration,
    }
}

fn build_legacy_overlay(doc: LegacyAudienceStudyFile) -> Option<SoloAudienceOverlay> {
    let is_phase15 = doc
        .study_id
        .as_deref()
        .is_some_and(|s| s.contains("phase15"))
        || doc.ranked_wave1_finalists.is_some();
    let modes = doc.ranked_wave1_finalists.or(doc.ranked_solo_modes)?;
    if modes.is_empty() {
        return None;
    }
    let mut by_archetype: Map<String, Value> = Map::new();
    let mut by_variant: Map<String, Value> = Map::new();
    for m in modes {
        let mut cohorts = Map::new();
        for (ck, cv) in m.by_cohort {
            cohorts.insert(
                ck,
                json!({
                    "score1To5": cv.score_1_to_5,
                    "actionApp": cv.action_app_pct.or(cv.action_app).unwrap_or(0.0),
                }),
            );
        }
        let entry = json!({
            "archetype": m.archetype,
            "variantId": m.id,
            "unifiedSoloBgg": m.unified_solo_bgg,
            "quantSoloCqrBgg": m.quant_solo_cqr_bgg,
            "quantCqr80": m.quant_cqr80,
            "unified1PApprovalPct": m.unified_1p_approval_pct,
            "topChoiceSharePct": m.top_choice_share_pct,
            "byCohort": Value::Object(cohorts),
        });
        let prev_bgg = by_archetype
            .get(&m.archetype)
            .and_then(|v| v.get("unifiedSoloBgg"))
            .and_then(Value::as_f64);
        if prev_bgg.is_none_or(|b| m.unified_solo_bgg > b) {
            by_archetype.insert(m.archetype, entry.clone());
        }
        by_variant.insert(m.id, entry);
    }
    Some(SoloAudienceOverlay {
        study_label: Some(if is_phase15 { "Phase 1.5" } else { "Phase 1" }.to_owned()),
        by_archetype: Value::Object(by_archetype),
        by_variant: Value::Object(by_variant),
        wave_best_bgg: HashMap::new(),
        calibration: Value::Null,
    })
}

/// Lists candidate calibration file paths across `data_dir`, `audience_dir`, and `repo_audience_dir`.
#[must_use]
pub fn solo_calibration_candidate_paths(cfg: &LabdConfig) -> Vec<(&'static str, PathBuf)> {
    let mut out = Vec::new();
    let repo_aud = cfg.repo_audience_dir();
    for (tag, name) in [
        ("cqr3", "solo-cqr-v3-calibration.json"),
        ("cqr2", "solo-cqr-v2-calibration.json"),
        ("p15", "solo_phase15_bgg_study.json"),
    ] {
        if let Some(p) = safe_resolve(&cfg.data_dir, &format!("audience/{name}")) {
            out.push((tag, p));
        }
        if let Some(p) = safe_resolve(&cfg.data_dir, name) {
            out.push((tag, p));
        }
        if let Some(p) = safe_resolve(&cfg.audience_dir, name) {
            out.push((tag, p));
        }
        if let Some(p) = safe_resolve(&repo_aud, name) {
            out.push((tag, p));
        }
    }
    out
}

/// Loads and parses the highest-priority Solo audience calibration study into exact `LLLab` shapes.
#[must_use]
pub fn load_solo_audience_overlay(cfg: &LabdConfig) -> SoloAudienceOverlay {
    for (_, path) in solo_calibration_candidate_paths(cfg) {
        let Some((val, _, _)) = read_json_with_stat(&path) else {
            continue;
        };
        if let Ok(doc) = serde_json::from_value::<SoloCqrCalibrationFile>(val.clone()) {
            return build_cqr_overlay(doc);
        }
        if let Ok(legacy) = serde_json::from_value::<LegacyAudienceStudyFile>(val)
            && let Some(overlay) = build_legacy_overlay(legacy)
        {
            return overlay;
        }
    }
    SoloAudienceOverlay::empty()
}

/// Extracts concise human-readable common solo axis chips from a config's `config_json`
/// (matching `extractCommonSoloChips` in `apps/lllab/src/lib/domain/solo.ts`).
#[must_use]
pub fn extract_common_solo_chips(config_json: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<Value>(config_json) else {
        return Vec::new();
    };
    let Some(common) = val.get("common").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut chips = Vec::new();

    if let Some(board) = common.get("board").and_then(Value::as_str) {
        let label = match board {
            "open-table" => "Open table",
            "arena-r2" => "Arena R2 (19 hex)",
            "playmat-r3-pm9" => "Play Mat · 9 loops",
            "playmat-r3-pm18" => "Play Mat · 18 loops",
            other => other,
        };
        chips.push(label.to_owned());
    }
    if let Some(turn_order) = common.get("turn_order").and_then(Value::as_str) {
        let label = match turn_order {
            "Choice" | "choice" => "Choice",
            "MoveFirst" | "move-first" => "Move → Play → Power",
            "PlayThenMove" | "play-then-move" => "Play → Power → Move",
            other => other,
        };
        chips.push(label.to_owned());
    }
    if let Some(clock) = common.get("clock").and_then(Value::as_object) {
        if let Some(deck_size) = clock
            .get("deck-as-clock")
            .and_then(|v| v.get("deck_size"))
            .and_then(Value::as_u64)
        {
            chips.push(format!("{deck_size}-card deck clock"));
        } else if let Some(clock_turns) = clock
            .get("separate-clock")
            .and_then(|v| v.get("clock_turns"))
            .and_then(Value::as_u64)
        {
            chips.push(format!("{clock_turns}-turn clock"));
        }
    }
    if let Some(def) = common.get("defense_slot").and_then(Value::as_str) {
        let label = match def {
            "sanctuary" => "Sanctuary",
            "know-how" => "Know-How",
            other => other,
        };
        chips.push(label.to_owned());
    }
    if let Some(er) = common.get("erosion").and_then(Value::as_str)
        && er != "none"
    {
        let label = match er {
            "wake-collapse" => "Wake collapse",
            "remove-goal-matching" => "Erode matching goal",
            "remove-any-uninhabited" => "Erode uninhabited",
            other => other,
        };
        chips.push(label.to_owned());
    }
    if let Some(cc) = common.get("charm_command").and_then(Value::as_str) {
        let label = match cc {
            "verbatim-pawn" => "Charm/Cmd: Verbatim pawn",
            "mode-verb" => "Charm/Cmd: Mode verb",
            "cursed-self" => "Charm/Cmd: Cursed self",
            "strip-deck91" => "91-card stripped deck",
            other => other,
        };
        chips.push(label.to_owned());
    }
    if let Some(luck) = common.get("luck_mode").and_then(Value::as_str) {
        let label = match luck {
            "draw2-keep3-return-bottom" => "Luck: Draw 2, keep 3",
            "top-deck-power" => "Luck: Top-deck power",
            "discard-and-draw" => "Luck: Discard & draw",
            other => other,
        };
        chips.push(label.to_owned());
    }
    if common
        .get("restless_labyrinth")
        .and_then(Value::as_bool)
        == Some(true)
    {
        chips.push("Restless Labyrinth".to_owned());
    }
    chips
}
