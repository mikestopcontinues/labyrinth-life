//! Typed `serde` parser for real Solo audience calibration studies (`solo-cqr-v3-calibration.json`,
//! `solo-cqr-v2-calibration.json`, legacy Phase 1/1.5 studies) plus `commonAxes` chip extraction.

use super::overlay_types::{
    LegacyAudienceStudyFile, SoloCohortOverlay, SoloCqrCalibrationFile, SoloVariantOverlay,
    SoloWave2Overlay,
};
use crate::cache::LabdCache;
use crate::config::LabdConfig;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

/// Resolves a finalist's canonical archetype slug from explicit JSON metadata,
/// known `(label -> archetype)` mappings, or canonical `mode_prefix` identifiers —
/// avoiding fragile wave-versioned engine-label prefix tables.
fn resolve_finalist_archetype(
    mode_prefix: &str,
    engine_label: &str,
    explicit_archetype: Option<&str>,
    archetype_by_label: &HashMap<String, String>,
) -> String {
    if let Some(arch) = explicit_archetype.filter(|s| !s.is_empty()) {
        return arch.to_owned();
    }
    if let Some(arch) = archetype_by_label.get(engine_label) {
        return arch.clone();
    }
    let prefix = match mode_prefix {
        "LL_PATRON" => Some("patron-tour"),
        "LL_SHADOW" => Some("shadow-hunt"),
        "LL_BOTH5" => Some("the-other-you"),
        "LL_WAKE" => Some("usurpers-wake"),
        "LL_DEVIL" => Some("devils-arithmetic"),
        "LL_THIEVES" => Some("no-honor-among-thieves"),
        "LL_FERRY" => Some("the-ferryman"),
        _ => None,
    };
    if let Some(arch) = prefix {
        return arch.to_owned();
    }
    let head = engine_label.split('/').next().unwrap_or(engine_label);
    match head {
        "usurpers-wake" | "wake-final" => "usurpers-wake",
        "other-you" | "the-other-you" | "other-final" => "the-other-you",
        "devils-arith" | "devils-arithmetic" | "devil-final" => "devils-arithmetic",
        "shadow-hunt" | "shadow-final" => "shadow-hunt",
        "patron-tour" => "patron-tour",
        "ferryman" | "the-ferryman" => "the-ferryman",
        "no-honor" | "no-honor-among-thieves" => "no-honor-among-thieves",
        other => other,
    }
    .to_owned()
}

fn build_cqr_overlay(doc: SoloCqrCalibrationFile) -> SoloAudienceOverlay {
    let mut by_archetype: BTreeMap<String, SoloVariantOverlay> = BTreeMap::new();
    let mut by_variant: BTreeMap<String, SoloVariantOverlay> = BTreeMap::new();
    let mut archetype_by_label: HashMap<String, String> = HashMap::new();
    let mut wave2_enhanced_by_label: HashMap<String, bool> = HashMap::new();

    for row in &doc.all23_phase2_quant_v2 {
        archetype_by_label.insert(row.label.clone(), row.archetype.clone());
        wave2_enhanced_by_label.insert(row.label.clone(), row.wave2_enhanced);
        let entry = SoloVariantOverlay {
            archetype: row.archetype.clone(),
            variant_id: row.label.clone(),
            unified_solo_bgg: row.solo_cqr_v2.point_bgg,
            baseline_solo_bgg: None,
            quant_solo_cqr_bgg: row.solo_cqr_v2.point_bgg,
            quant_cqr80: Some(row.solo_cqr_v2.ci80),
            unified_1p_approval_pct: row.poll.p_rec_plus * 100.0,
            top_choice_share_pct: row.poll.p_best * 100.0,
            poll_best_pct: Some(row.poll.p_best * 100.0),
            avatar_rec_plus_pct: None,
            avatar_bounce_pct: None,
            mech_delta_bgg: Some(row.mech_health.mech_delta_bgg),
            is_finalist_unified: Some(false),
            is_wave2_enhanced: Some(row.wave2_enhanced),
            r10_policy_undertrained: None,
            r10_note: None,
            by_cohort: BTreeMap::new(),
            wave2: None,
        };
        if by_archetype
            .get(&row.archetype)
            .is_none_or(|prev| row.solo_cqr_v2.point_bgg > prev.unified_solo_bgg)
        {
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
        archetype_by_label.insert(eval_row.label.clone(), eval_row.archetype.clone());
        let upgraded = if let Some(prev) = by_variant.get(&eval_row.label) {
            SoloVariantOverlay {
                unified_solo_bgg: eval_row.unified_solo_bgg_v3,
                quant_solo_cqr_bgg: eval_row.quant_solo_cqr_v3_bgg,
                quant_cqr80: Some(eval_row.ci80),
                r10_policy_undertrained: Some(eval_row.r10_policy_undertrained),
                r10_note: eval_row.r10_note.clone(),
                ..prev.clone()
            }
        } else {
            SoloVariantOverlay {
                archetype: eval_row.archetype.clone(),
                variant_id: eval_row.label.clone(),
                unified_solo_bgg: eval_row.unified_solo_bgg_v3,
                baseline_solo_bgg: None,
                quant_solo_cqr_bgg: eval_row.quant_solo_cqr_v3_bgg,
                quant_cqr80: Some(eval_row.ci80),
                unified_1p_approval_pct: 0.0,
                top_choice_share_pct: 0.0,
                poll_best_pct: None,
                avatar_rec_plus_pct: None,
                avatar_bounce_pct: None,
                mech_delta_bgg: None,
                is_finalist_unified: Some(false),
                is_wave2_enhanced: Some(true),
                r10_policy_undertrained: Some(eval_row.r10_policy_undertrained),
                r10_note: eval_row.r10_note.clone(),
                by_cohort: BTreeMap::new(),
                wave2: None,
            }
        };
        by_variant.insert(eval_row.label.clone(), upgraded);
    }

    if let Some(bt) = doc.pairwise_bradley_terry_tournament.as_ref() {
        for row in &bt.leaderboard {
            archetype_by_label.insert(row.engine_label.clone(), row.archetype.clone());
        }
    }

    let mut finalists: Vec<(f64, String, Value)> = Vec::new();
    for fin in &doc.finalist_unified_summary {
        let archetype = resolve_finalist_archetype(
            &fin.mode_prefix,
            &fin.engine_label,
            fin.archetype.as_deref(),
            &archetype_by_label,
        );
        let base = &fin.current_baseline;
        let w2 = &fin.wave2_zero_component_enhanced;
        let is_already_w2 = wave2_enhanced_by_label
            .get(&fin.engine_label)
            .copied()
            .unwrap_or(false);
        let active = if is_already_w2 { w2 } else { base };

        let by_cohort: BTreeMap<String, SoloCohortOverlay> = base
            .by_shared_box_cohort_d1_to_5
            .iter()
            .map(|(ck, &score)| {
                (
                    ck.clone(),
                    SoloCohortOverlay {
                        score_1_to_5: score,
                        action_app: 0.0,
                    },
                )
            })
            .collect();
        let wave2 = SoloWave2Overlay {
            unified_solo_bgg: w2.unified_solo_bgg_v2,
            unified_ci80: w2.unified_ci80,
            poll_1p_rec_plus_pct: w2.poll_1p_rec_plus * 100.0,
            avatar_rec_plus_pct: w2.avatar_rec_plus * 100.0,
            avatar_bounce_pct: w2.avatar_bounce * 100.0,
            structural_lift_bgg: fin.wave2_structural_lift_bgg,
            avatar_lift_bgg: fin.wave2_avatar_lift_bgg,
            by_cohort_d1_to_5: w2
                .by_shared_box_cohort_d1_to_5
                .iter()
                .map(|(k, &v)| (k.clone(), v))
                .collect(),
        };
        let existing_variant = by_variant.get(&fin.engine_label);
        let unified_entry = SoloVariantOverlay {
            archetype: archetype.clone(),
            variant_id: fin.engine_label.clone(),
            unified_solo_bgg: active.unified_solo_bgg_v2,
            baseline_solo_bgg: Some(base.unified_solo_bgg_v2),
            quant_solo_cqr_bgg: active.quant_solo_cqr_v2_bgg,
            quant_cqr80: Some(active.unified_ci80),
            unified_1p_approval_pct: active.poll_1p_rec_plus * 100.0,
            top_choice_share_pct: active.poll_1p_best * 100.0,
            poll_best_pct: Some(active.poll_1p_best * 100.0),
            avatar_rec_plus_pct: Some(active.avatar_rec_plus * 100.0),
            avatar_bounce_pct: Some(active.avatar_bounce * 100.0),
            mech_delta_bgg: Some(active.mech_delta_bgg),
            is_finalist_unified: Some(true),
            is_wave2_enhanced: Some(is_already_w2),
            r10_policy_undertrained: existing_variant.and_then(|v| v.r10_policy_undertrained),
            r10_note: existing_variant.and_then(|v| v.r10_note.clone()),
            by_cohort,
            wave2: Some(wave2),
        };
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

    let sb_r = &doc
        .validation_summary
        .rating_and_split_conformal_slices
        .shared_boxes_2p_plus;
    let sb_p = &doc
        .validation_summary
        .poll_rec_plus_slices
        .shared_boxes_2p_plus;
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
        by_archetype: serde_json::to_value(&by_archetype).unwrap_or_else(|_| json!({})),
        by_variant: serde_json::to_value(&by_variant).unwrap_or_else(|_| json!({})),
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
    let mut by_archetype: BTreeMap<String, SoloVariantOverlay> = BTreeMap::new();
    let mut by_variant: BTreeMap<String, SoloVariantOverlay> = BTreeMap::new();
    for m in modes {
        let by_cohort: BTreeMap<String, SoloCohortOverlay> = m
            .by_cohort
            .into_iter()
            .map(|(ck, cv)| {
                (
                    ck,
                    SoloCohortOverlay {
                        score_1_to_5: cv.score_1_to_5,
                        action_app: cv.action_app_pct.or(cv.action_app).unwrap_or(0.0),
                    },
                )
            })
            .collect();
        let entry = SoloVariantOverlay {
            archetype: m.archetype.clone(),
            variant_id: m.id.clone(),
            unified_solo_bgg: m.unified_solo_bgg,
            baseline_solo_bgg: None,
            quant_solo_cqr_bgg: m.quant_solo_cqr_bgg,
            quant_cqr80: m.quant_cqr80,
            unified_1p_approval_pct: m.unified_1p_approval_pct,
            top_choice_share_pct: m.top_choice_share_pct,
            poll_best_pct: None,
            avatar_rec_plus_pct: None,
            avatar_bounce_pct: None,
            mech_delta_bgg: None,
            is_finalist_unified: None,
            is_wave2_enhanced: None,
            r10_policy_undertrained: None,
            r10_note: None,
            by_cohort,
            wave2: None,
        };
        if by_archetype
            .get(&m.archetype)
            .is_none_or(|prev| m.unified_solo_bgg > prev.unified_solo_bgg)
        {
            by_archetype.insert(m.archetype, entry.clone());
        }
        by_variant.insert(m.id, entry);
    }
    Some(SoloAudienceOverlay {
        study_label: Some(if is_phase15 { "Phase 1.5" } else { "Phase 1" }.to_owned()),
        by_archetype: serde_json::to_value(&by_archetype).unwrap_or_else(|_| json!({})),
        by_variant: serde_json::to_value(&by_variant).unwrap_or_else(|_| json!({})),
        wave_best_bgg: HashMap::new(),
        calibration: Value::Null,
    })
}

/// Lists candidate calibration file paths across `data_dir`, `audience_dir`, and `repo_audience_dir`.
#[must_use]
pub fn solo_calibration_candidate_paths(cfg: &LabdConfig) -> Vec<(&'static str, PathBuf)> {
    let mut out = Vec::new();
    for (tag, name) in [
        ("cqr3", "solo-cqr-v3-calibration.json"),
        ("cqr2", "solo-cqr-v2-calibration.json"),
        ("p15", "solo_phase15_bgg_study.json"),
    ] {
        for (_, path) in cfg.audience_candidate_paths(name) {
            out.push((tag, path));
        }
    }
    out
}

fn parse_solo_overlay_from_path(path: &Path) -> Option<SoloAudienceOverlay> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let cqr_err = match serde_json::from_str::<SoloCqrCalibrationFile>(&text) {
        Ok(doc) => return Some(build_cqr_overlay(doc)),
        Err(err) => err,
    };
    let legacy_err = match serde_json::from_str::<LegacyAudienceStudyFile>(&text) {
        Ok(legacy) => {
            if let Some(overlay) = build_legacy_overlay(legacy) {
                return Some(overlay);
            }
            "legacy study contained no ranked solo modes".to_owned()
        }
        Err(err) => err.to_string(),
    };
    tracing::warn!(
        path = %path.display(),
        cqr_error = %cqr_err,
        legacy_error = %legacy_err,
        "failed to parse solo calibration candidate JSON"
    );
    None
}

/// Cached, `spawn_blocking`-parsed Solo audience calibration overlay with candidate-priority
/// and file-stat invalidation.
pub async fn load_solo_audience_overlay_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
) -> Arc<SoloAudienceOverlay> {
    let candidates = solo_calibration_candidate_paths(cfg);
    if let Some((overlay, _, _)) = cache
        .solo_overlay
        .get_or_load_candidates(
            "solo-audience-overlay",
            &candidates,
            parse_solo_overlay_from_path,
        )
        .await
    {
        return overlay;
    }
    Arc::new(SoloAudienceOverlay::empty())
}

/// Loads and parses the highest-priority Solo audience calibration study into exact `LLLab` shapes.
#[must_use]
pub fn load_solo_audience_overlay(cfg: &LabdConfig) -> SoloAudienceOverlay {
    for (_, path) in solo_calibration_candidate_paths(cfg) {
        if let Some(overlay) = parse_solo_overlay_from_path(&path) {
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
    if common.get("restless_labyrinth").and_then(Value::as_bool) == Some(true) {
        chips.push("Restless Labyrinth".to_owned());
    }
    chips
}
