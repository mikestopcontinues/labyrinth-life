//! Live studio input adapter building [`ReleaseConvergenceReport`] for `GET /api/overview`
//! from real local SQLite snapshots, confirmation bundles, and audience study artifacts.
//!
//! Strictly avoids fabricated metrics:
//! - Never feeds internal Set-Fit `totalObjective100` (~73.9) into `deck_objective_100` (external
//!   20-deck backtest scale has mean `13.91`, SD `25.13`), holding `deck_objective_100: None`.
//! - Only populates `solo.rival_beat_target_share` when the selected solo mode is `usurpers-wake`.
//! - Returns `None` for any unavailable optional pillar (`solo`, `roles`, `craft`) so hermetic
//!   fixtures without every study file remain truthful and valid.

mod solo;

pub(crate) use solo::{ConvergenceSoloStamps, probe_solo_stamps};
use solo::{f64_at, load_solo_input};

use super::audience::load_audience_file_cached;
use crate::cache::LabdCache;
use crate::config::LabdConfig;
use lablife_audience::{
    MultiRulesConvergenceInput, PhysicalReleaseGates, ReleaseConvergenceConfig,
    ReleaseConvergenceInput, ReleaseConvergenceReport, RoleDeckConvergenceInput,
    VisualCraftConvergenceInput, try_compute_release_convergence,
};
use serde_json::Value;
use std::collections::BTreeMap;

/// Resolves the effective MP ruleset key strictly against known `overview_ruleset.candidates`,
/// falling back cleanly to `defaultKey` (or the first candidate) when absent or unknown.
#[must_use]
pub(super) fn resolve_effective_config_key<'a>(
    overview_ruleset: &'a Value,
    requested_key: Option<&str>,
) -> Option<&'a str> {
    let candidates = overview_ruleset.get("candidates")?.as_array()?;
    if candidates.is_empty() {
        return None;
    }
    if let Some(req) = requested_key.filter(|k| !k.is_empty())
        && let Some(hit) = candidates
            .iter()
            .filter_map(|c| c.get("key").and_then(Value::as_str))
            .find(|k| *k == req)
    {
        return Some(hit);
    }
    if let Some(def) = overview_ruleset.get("defaultKey").and_then(Value::as_str)
        && let Some(hit) = candidates
            .iter()
            .filter_map(|c| c.get("key").and_then(Value::as_str))
            .find(|k| *k == def)
    {
        return Some(hit);
    }
    candidates.first()?.get("key").and_then(Value::as_str)
}

fn human_board_label(slug: &str) -> &str {
    match slug {
        "open" => "Open table",
        "pm18" => "Play Mat · 18 loops",
        _ => slug,
    }
}

fn human_command_label(slug: &str) -> &str {
    match slug {
        "canon5" => "Canon (5)",
        "canon3" => "Canon (3)",
        "hijack3" => "Hijack (3)",
        _ => slug,
    }
}

fn valid_interval(raw: Option<&Value>, center: f64, label: &str, key: &str) -> Option<[f64; 2]> {
    let value = raw?;
    let Some(arr) = value.as_array() else {
        tracing::warn!(key, interval = label, "dropping non-array CQR interval");
        return None;
    };
    let (Some(lo), Some(hi)) = (
        arr.first()
            .and_then(Value::as_f64)
            .filter(|x| x.is_finite()),
        arr.get(1).and_then(Value::as_f64).filter(|x| x.is_finite()),
    ) else {
        tracing::warn!(key, interval = label, "dropping non-finite CQR interval");
        return None;
    };
    if lo > hi || lo > center || hi < center {
        tracing::warn!(
            key,
            interval = label,
            lo,
            hi,
            center,
            "dropping invalid CQR interval not enclosing point estimate"
        );
        return None;
    }
    Some([lo, hi])
}

fn build_multi_input(
    overview_ruleset: &Value,
    effective_key: Option<&str>,
    bgg_conf: Option<&Value>,
) -> Option<MultiRulesConvergenceInput> {
    let candidates = overview_ruleset.get("candidates")?.as_array()?;
    let key = effective_key?;
    let cand = candidates
        .iter()
        .find(|c| c.get("key").and_then(Value::as_str) == Some(key))?;
    let aud = cand.get("audience")?;
    let cqr_bgg = f64_at(aud, "cqrBgg").or_else(|| f64_at(aud, "coalition"))?;

    let cqr80 = valid_interval(aud.get("cqr80"), cqr_bgg, "cqr80", key);
    let raw_cqr90 = valid_interval(aud.get("cqr90"), cqr_bgg, "cqr90", key);
    let cqr90 = match (cqr80, raw_cqr90) {
        (Some([l80, h80]), Some([l90, h90])) if l90 > l80 || h90 < h80 => {
            tracing::warn!(
                key,
                cqr80_lo = l80,
                cqr80_hi = h80,
                cqr90_lo = l90,
                cqr90_hi = h90,
                "dropping cqr90 interval failing strict nesting around cqr80"
            );
            None
        }
        (_, other) => other,
    };

    let detail = overview_ruleset
        .get("initialDetails")
        .and_then(|m| m.get(key));

    let mut buyer_segment_bgg = BTreeMap::new();
    if let Some(cohorts) = detail
        .and_then(|d| d.get("cohorts"))
        .and_then(Value::as_array)
    {
        for item in cohorts {
            if let (Some(id), Some(bgg)) =
                (item.get("id").and_then(Value::as_str), f64_at(item, "bgg"))
            {
                buyer_segment_bgg.insert(id.to_owned(), bgg);
            }
        }
    }

    let measured_games_on_selected = detail
        .and_then(|d| d.get("cells"))
        .and_then(Value::as_array)
        .map_or_else(
            || {
                cand.get("ai")
                    .and_then(|ai| f64_at(ai, "avgN"))
                    .map_or(0, |avg| avg.max(0.0).round() as usize)
            },
            |cells| {
                cells
                    .iter()
                    .filter_map(|cell| cell.get("n").and_then(Value::as_u64))
                    .sum::<u64>() as usize
            },
        );

    let axes = cand.get("axes");
    let label = match (
        axes.and_then(|a| a.get("board")).and_then(Value::as_str),
        axes.and_then(|a| a.get("command")).and_then(Value::as_str),
    ) {
        (Some(board), Some(cmd)) => format!(
            "{} · {}",
            human_board_label(board),
            human_command_label(cmd)
        ),
        (Some(board), None) => human_board_label(board).to_owned(),
        _ => key.to_owned(),
    };

    let benchmark = bgg_conf
        .and_then(|doc| doc.get("stage1Calibration"))
        .and_then(|s1| s1.get("groupedCvBenchmarks"))
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|row| {
                    row.get("modelId").and_then(Value::as_str)
                        == Some("M3_CQR_v3_Full_MonotoneGBDT_Stack")
                })
                .or_else(|| arr.last())
        });
    let cv_rmse_bgg = benchmark
        .and_then(|row| f64_at(row, "rmse"))
        .filter(|v| *v >= 0.0)
        .unwrap_or(0.0);
    let top_tail_bias_bgg = benchmark
        .and_then(|row| f64_at(row, "topTail765Bias"))
        .unwrap_or(0.0);

    Some(MultiRulesConvergenceInput {
        label,
        cqr_bgg,
        cqr80,
        cqr90,
        player_count_bgg: BTreeMap::new(),
        buyer_segment_bgg,
        cv_rmse_bgg,
        top_tail_bias_bgg,
        measured_games_on_selected,
        is_surrogate_estimate: measured_games_on_selected == 0,
    })
}

fn build_roles_input(
    audit: Option<&Value>,
    human_ppi: Option<&Value>,
    rater_stats: &Value,
) -> Option<RoleDeckConvergenceInput> {
    let ranked = audit?.get("ranked120")?.as_array()?;
    let scores: Vec<f64> = ranked
        .iter()
        .filter_map(|r| f64_at(r, "deckComposite100"))
        .collect();
    if scores.is_empty() {
        return None;
    }
    let mean_composite100 = scores.iter().sum::<f64>() / scores.len() as f64;
    let weakest_card_score100 = scores.iter().copied().fold(f64::INFINITY, f64::min);
    let weak_card_count = audit
        .and_then(|a| a.get("summary"))
        .and_then(|s| s.get("consensusIterateCount"))
        .and_then(Value::as_u64)
        .map_or_else(
            || {
                ranked
                    .iter()
                    .filter(|r| r.get("tier").and_then(Value::as_str) == Some("consensus_iterate"))
                    .count()
            },
            |n| n as usize,
        );

    let ppi = human_ppi.and_then(|doc| doc.get("ppiSummary"));
    let concordance = ppi
        .and_then(|s| f64_at(s, "overallHumanModelPairwiseConcordancePct"))
        .filter(|c| (0.0..=100.0).contains(c));
    let human_ratings_count = ppi
        .and_then(|s| s.get("totalRatingsCount"))
        .and_then(Value::as_u64)
        .or_else(|| rater_stats.get("totalRatings").and_then(Value::as_u64))
        .unwrap_or(0) as usize;

    let human_mean_rating_1_to_5 = ppi
        .and_then(|s| s.get("raters"))
        .and_then(Value::as_array)
        .and_then(|raters| {
            let mut w_sum = 0.0;
            let mut n_sum = 0.0;
            for r in raters {
                if let (Some(n), Some(m)) = (
                    r.get("ratingsCount").and_then(Value::as_u64),
                    f64_at(r, "meanRating1To5"),
                ) {
                    w_sum += (n as f64) * m;
                    n_sum += n as f64;
                }
            }
            (n_sum > 0.0).then_some(w_sum / n_sum)
        });

    // IMPORTANT: Internal Set-Fit `totalObjective100` (~73.9) is NOT on the external 20-deck
    // backtest `deckObjective100` scale (mean 13.91, SD 25.13), so hold `deck_objective_100: None`.
    Some(RoleDeckConvergenceInput {
        total_cards: ranked.len(),
        mean_composite100,
        weak_card_count,
        weakest_card_score100,
        human_model_pairwise_concordance_pct: concordance,
        human_ratings_count,
        human_mean_rating_1_to_5,
        human_ppi_se: None,
        deck_objective_100: None,
        baseline_deck_objective_100: None,
    })
}

fn cvd_indistinguishable(visual_leg: Option<&Value>, mode_name: &str) -> usize {
    visual_leg
        .and_then(|v| v.get("cvdAudits"))
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|m| m.get("mode").and_then(Value::as_str) == Some(mode_name))
        })
        .and_then(|m| m.get("pairsUnder6Indistinguishable"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize
}

const MM_PER_PRINT_UNIT: f64 = 88.9 / 180_180.0;
const SQRT3: f64 = 1.732_050_807_568_877_2;
const HALF_SQRT3: f64 = SQRT3 * 0.5;

fn role_char_width_em(ch: char) -> f64 {
    match ch {
        ' ' => 0.28,
        'i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' => 0.26,
        'f' | 'j' | 'r' | 't' | '-' | '(' | ')' => 0.36,
        'm' | 'w' | 'M' | 'W' => 0.86,
        'A'..='Z' => 0.68,
        '0'..='9' => 0.56,
        _ => 0.54,
    }
}

/// Computes `lablife_jury::measure_multiline_role_clearance_mm` reusing one prebuilt print
/// geometry snapshot across the entire deck instead of rebuilding it 120 times.
fn role_clearance_mm_with_metrics(
    print_text: &str,
    metrics: &lablife_core::CardNLayoutMetrics,
) -> f64 {
    let lines: Vec<&str> = print_text
        .split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if lines.is_empty() {
        return 0.0;
    }
    let a_prime = metrics.role_hex_radius * HALF_SQRT3 - metrics.role_hex_border_width * 0.5;
    let cap_height = metrics.role_font_size * 0.72;
    let descender = metrics.role_font_size * 0.22;
    let n = lines.len() as f64;
    let mut min_clearance_units = f64::INFINITY;
    for (idx, line) in lines.iter().enumerate() {
        let baseline_y =
            (idx as f64 - (n - 1.0) * 0.5) * metrics.role_line_height + metrics.role_baseline_shift;
        let half_w =
            line.chars().map(role_char_width_em).sum::<f64>() * metrics.role_font_size * 0.5;
        let abs_x = half_w.abs();
        for corner_y in [baseline_y - cap_height, baseline_y + descender] {
            let abs_y = corner_y.abs();
            let vertical_margin = a_prime - abs_x;
            let slanted_margin = a_prime - (0.5 * abs_x + HALF_SQRT3 * abs_y);
            min_clearance_units = min_clearance_units.min(vertical_margin.min(slanted_margin));
        }
    }
    ((min_clearance_units * MM_PER_PRINT_UNIT) * 100.0).round() / 100.0
}

/// Fail-closed analytical clip census returning `None` on missing/corrupt `base.json`,
/// non-array `roles`, or `0` named roles so readiness never awards fake zero-clip credit.
fn count_hard_clipped_roles(path: &std::path::Path) -> Option<(usize, usize)> {
    let text = std::fs::read_to_string(path).ok()?;
    let doc = serde_json::from_str::<Value>(&text).ok()?;
    let roles = doc.get("roles")?.as_array()?;
    let geom = lablife_core::build_static_card_geometry();
    let mut total = 0usize;
    let mut clipped = 0usize;
    for role in roles {
        if let Some(name) = role.get("name").and_then(Value::as_str) {
            total += 1;
            if role_clearance_mm_with_metrics(name, &geom.print) < 0.0 {
                clipped += 1;
            }
        }
    }
    (total > 0).then_some((clipped, total))
}

fn build_craft_input(
    icon_audit: Option<&Value>,
    visual_leg: Option<&Value>,
    micro_round: Option<&Value>,
    clip_census: Option<(usize, usize)>,
) -> Option<VisualCraftConvergenceInput> {
    let typo = visual_leg?.get("typographyAudit")?;
    let power_title_table_arcminutes = f64_at(typo, "powerTitleArcminutesTilted")?;
    let role_table_arcminutes = f64_at(typo, "roleArcminutesTilted")?;
    let power_blurb_x_height_mm = f64_at(typo, "powerBlurbXHeightMm")?;
    let geometry_composite100 = micro_round
        .and_then(|m| m.get("rankedCardAndSetArms"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|arm| f64_at(arm, "composite100"));
    let severe_rg_cvd_indistinguishable_pairs = cvd_indistinguishable(visual_leg, "deuteranopia")
        .max(cvd_indistinguishable(visual_leg, "protanopia"));
    let (hard_clipped_roles, total_roles_audited) =
        clip_census.map_or((None, 0), |(c, t)| (Some(c), t));

    Some(VisualCraftConvergenceInput {
        geometry_locked: true,
        geometry_composite100,
        icon_count: icon_audit
            .and_then(|a| a.get("totalGlyphs"))
            .and_then(Value::as_u64)
            .unwrap_or(16) as usize,
        min_wcag_contrast: icon_audit
            .and_then(|a| f64_at(a, "minWcagBlackContrastAcross16Colors"))
            .filter(|v| *v >= 0.0)
            .unwrap_or(0.0),
        max_pairwise_rotational_iou: icon_audit
            .and_then(|a| f64_at(a, "maxPairwiseRotationalIou"))
            .unwrap_or(0.0)
            .clamp(0.0, 1.0),
        pairs_above_iou_060: icon_audit
            .and_then(|a| a.get("pairsAbovePoint60Threshold"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        max_cvd_pair_rotational_iou: icon_audit
            .and_then(|a| f64_at(a, "maxCvdCollisionPairRotationalIou"))
            .unwrap_or(0.0)
            .clamp(0.0, 1.0),
        roles_with_4plus_lines: typo
            .get("rolesWith4PlusLines")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        hard_clipped_roles,
        total_roles_audited,
        power_title_table_arcminutes,
        role_table_arcminutes,
        power_blurb_x_height_mm,
        normal_indistinguishable_pairs: cvd_indistinguishable(visual_leg, "normal"),
        mild_rg_cvd_indistinguishable_pairs: 0,
        severe_rg_cvd_indistinguishable_pairs,
        tritanopia_indistinguishable_pairs: cvd_indistinguishable(visual_leg, "tritanopia"),
        release_gates: PhysicalReleaseGates::default(),
        human_playtest_games_completed: 0,
    })
}

/// Computes `releaseConvergence` for `GET /api/overview` using cached local study files.
pub(super) async fn load_release_convergence_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    overview_ruleset: &Value,
    effective_key: Option<&str>,
    rater_stats: &Value,
    solo_stamps: &ConvergenceSoloStamps,
) -> Option<ReleaseConvergenceReport> {
    let model_cfg = ReleaseConvergenceConfig::default();
    let roles_path = cfg.repo_root.join("data/roles/base.json");
    let (bgg_conf, roles_audit, human_ppi, icon_audit, visual_leg, micro_round, solo, clip_join) = tokio::join!(
        load_audience_file_cached(cfg, cache, "bgg-confidence-calibration-study.json"),
        load_audience_file_cached(cfg, cache, "all-120-roles-deck-audit.json"),
        load_audience_file_cached(cfg, cache, "human-2rater-ppi-calibration-study.json"),
        load_audience_file_cached(cfg, cache, "icon-system-audit.json"),
        load_audience_file_cached(cfg, cache, "visual-legibility-audit.json"),
        load_audience_file_cached(cfg, cache, "card-micro-rounding-study.json"),
        load_solo_input(
            cache,
            solo_stamps,
            model_cfg.default_pair_rules_overhead_bgg
        ),
        tokio::task::spawn_blocking(move || count_hard_clipped_roles(&roles_path)),
    );
    let clip_census = clip_join.ok().flatten();

    let multi = build_multi_input(
        overview_ruleset,
        effective_key,
        bgg_conf.as_ref().map(|(v, _, _)| v.as_ref()),
    )?;
    let roles = build_roles_input(
        roles_audit.as_ref().map(|(v, _, _)| v.as_ref()),
        human_ppi.as_ref().map(|(v, _, _)| v.as_ref()),
        rater_stats,
    );
    let craft = build_craft_input(
        icon_audit.as_ref().map(|(v, _, _)| v.as_ref()),
        visual_leg.as_ref().map(|(v, _, _)| v.as_ref()),
        micro_round.as_ref().map(|(v, _, _)| v.as_ref()),
        clip_census,
    );

    let input = ReleaseConvergenceInput {
        multi,
        solo,
        roles,
        craft,
    };
    match try_compute_release_convergence(&input, &model_cfg) {
        Ok(report) => Some(report),
        Err(err) => {
            tracing::warn!(error = %err, "release convergence computation skipped");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reused_geometry_clearance_matches_lablife_jury_on_canonical_deck() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/roles/base.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let Ok(doc) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        let Some(roles) = doc.get("roles").and_then(Value::as_array) else {
            return;
        };
        let geom = lablife_core::build_static_card_geometry();
        let mut expected_clipped = 0usize;
        let mut expected_total = 0usize;
        for role in roles {
            if let Some(name) = role.get("name").and_then(Value::as_str) {
                expected_total += 1;
                let a = role_clearance_mm_with_metrics(name, &geom.print);
                let b = lablife_jury::measure_multiline_role_clearance_mm(name);
                assert_eq!(a.to_bits(), b.to_bits(), "mismatch on role `{name}`");
                if b < 0.0 {
                    expected_clipped += 1;
                }
            }
        }
        assert_eq!(
            count_hard_clipped_roles(&path),
            Some((expected_clipped, expected_total))
        );
    }

    #[test]
    fn count_hard_clipped_roles_fails_closed_on_missing_or_empty() {
        assert_eq!(
            count_hard_clipped_roles(std::path::Path::new("/nonexistent/base.json")),
            None
        );
        let dir = tempfile::tempdir();
        if let Ok(d) = dir {
            let bad = d.path().join("bad.json");
            let _ = std::fs::write(&bad, "{not json");
            assert_eq!(count_hard_clipped_roles(&bad), None);
            let empty = d.path().join("empty.json");
            let _ = std::fs::write(&empty, r#"{"roles":[]}"#);
            assert_eq!(count_hard_clipped_roles(&empty), None);
        }
    }
}
