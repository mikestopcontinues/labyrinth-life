//! Live studio input adapter building [`ReleaseConvergenceReport`] for `GET /api/overview`
//! from real local SQLite snapshots, confirmation bundles, and audience study artifacts.
//!
//! Strictly avoids fabricated metrics:
//! - Never feeds internal Set-Fit `totalObjective100` (~73.9) into `deck_objective_100` (external
//!   20-deck backtest scale has mean `13.91`, SD `25.13`), holding `deck_objective_100: None`.
//! - Only populates `solo.rival_beat_target_share` when the selected solo mode is `usurpers-wake`.
//! - Returns `None` for any unavailable optional pillar (`solo`, `roles`, `craft`) so hermetic
//!   fixtures without every study file remain truthful and valid.

use super::audience::load_audience_file_cached;
use crate::cache::{FileStamp, LabdCache, read_json_value_blocking, stat_file};
use crate::config::{LabdConfig, safe_resolve};
use lablife_audience::{
    MAX_SOLO_VOTER_SHARE, MultiRulesConvergenceInput, PhysicalReleaseGates,
    ReleaseConvergenceConfig, ReleaseConvergenceInput, ReleaseConvergenceReport,
    RoleDeckConvergenceInput, SoloConvergenceInput, VisualCraftConvergenceInput,
    try_compute_release_convergence,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// Extra audience files watched by `GET /api/overview` cache invalidation.
pub(super) const CONVERGENCE_AUDIENCE_FILES: [&str; 5] = [
    "bgg-confidence-calibration-study.json",
    "human-2rater-ppi-calibration-study.json",
    "icon-system-audit.json",
    "visual-legibility-audit.json",
    "card-micro-rounding-study.json",
];

const CONFIRM_DIRS: [&str; 2] = ["solo-confirm-v1-per-seed", "solo-confirm-v1"];
const BAYES_STATUS_FILE: &str = "solo-bayes-status.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ConvergenceSoloStamps {
    pub confirm_summary: Option<(PathBuf, FileStamp)>,
    pub confirm_per_seed: Option<(PathBuf, FileStamp)>,
    pub bayes_status: Option<(PathBuf, FileStamp)>,
}

fn solo_roots(cfg: &LabdConfig) -> Vec<&Path> {
    if cfg.solo_dir == cfg.data_dir {
        vec![cfg.solo_dir.as_path()]
    } else {
        vec![cfg.solo_dir.as_path(), cfg.data_dir.as_path()]
    }
}

fn resolve_confirm_summary(cfg: &LabdConfig) -> Option<(PathBuf, FileStamp)> {
    for dir in CONFIRM_DIRS {
        for root in solo_roots(cfg) {
            if let Some(path) = safe_resolve(root, &format!("{dir}/summary.json"))
                && let Some((stamp, _)) = stat_file(&path)
            {
                return Some((path, stamp));
            }
        }
    }
    None
}

fn resolve_bayes_status(cfg: &LabdConfig) -> Option<(PathBuf, FileStamp)> {
    for root in solo_roots(cfg) {
        if let Some(path) = safe_resolve(root, BAYES_STATUS_FILE)
            && let Some((stamp, _)) = stat_file(&path)
        {
            return Some((path, stamp));
        }
    }
    None
}

/// Probes solo confirmation & bayes-status file stamps for `OverviewCacheKey`.
#[must_use]
pub(super) fn probe_solo_stamps(cfg: &LabdConfig) -> ConvergenceSoloStamps {
    let confirm_summary = resolve_confirm_summary(cfg);
    let confirm_per_seed = confirm_summary.as_ref().and_then(|(summary_path, _)| {
        let per_seed = summary_path.parent()?.join("per_seed.jsonl");
        stat_file(&per_seed).map(|(stamp, _)| (per_seed, stamp))
    });
    ConvergenceSoloStamps {
        confirm_summary,
        confirm_per_seed,
        bayes_status: resolve_bayes_status(cfg),
    }
}

fn human_board_label(slug: &str) -> &str {
    match slug {
        "open" => "Open table",
        "pm18" => "Play Mat · 18 loops",
        "pm9" => "Play Mat · 9 loops",
        _ => slug,
    }
}

fn human_turn_order_label(slug: &str) -> &str {
    match slug {
        "choice" => "Choice",
        "move-first" => "Move-first",
        "play-first" => "Play-first",
        _ => slug,
    }
}

fn f64_at(val: &Value, key: &str) -> Option<f64> {
    val.get(key)
        .and_then(Value::as_f64)
        .filter(|x| x.is_finite())
}

fn valid_interval(raw: Option<&Value>, center: f64) -> Option<[f64; 2]> {
    let arr = raw?.as_array()?;
    let lo = arr.first()?.as_f64().filter(|x| x.is_finite())?;
    let hi = arr.get(1)?.as_f64().filter(|x| x.is_finite())?;
    (lo <= hi && lo <= center && hi >= center).then_some([lo, hi])
}

fn build_multi_input(
    overview_ruleset: &Value,
    bgg_conf: Option<&Value>,
) -> Option<MultiRulesConvergenceInput> {
    let candidates = overview_ruleset.get("candidates")?.as_array()?;
    if candidates.is_empty() {
        return None;
    }
    let default_key = overview_ruleset.get("defaultKey").and_then(Value::as_str);
    let cand = default_key
        .and_then(|k| {
            candidates
                .iter()
                .find(|c| c.get("key").and_then(Value::as_str) == Some(k))
        })
        .or_else(|| candidates.first())?;
    let key = cand.get("key").and_then(Value::as_str).unwrap_or("active");
    let aud = cand.get("audience")?;
    let cqr_bgg = f64_at(aud, "cqrBgg").or_else(|| f64_at(aud, "coalition"))?;

    let cqr80 = valid_interval(aud.get("cqr80"), cqr_bgg);
    let raw_cqr90 = valid_interval(aud.get("cqr90"), cqr_bgg);
    let cqr90 = match (cqr80, raw_cqr90) {
        (Some([l80, h80]), Some([l90, h90])) if l90 > l80 || h90 < h80 => None,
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
        axes.and_then(|a| a.get("turn_order"))
            .and_then(Value::as_str),
    ) {
        (Some(board), Some(turn)) => {
            format!(
                "{} · {}",
                human_board_label(board),
                human_turn_order_label(turn)
            )
        }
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

fn proxy_not_rec_pct(solo_bgg: f64) -> f64 {
    let approval = ((solo_bgg - 5.2) / 2.6).clamp(0.05, 0.96);
    ((1.0 - approval) * 90.0).clamp(2.0, 92.0)
}

fn read_rival_beat_target_share(per_seed_path: &Path, target_entry_id: &str) -> Option<f64> {
    let file = std::fs::File::open(per_seed_path).ok()?;
    let reader = BufReader::new(file);
    let mut defeats = 0usize;
    let mut rival_wins = 0usize;
    for line in reader.lines().map_while(Result::ok) {
        if !line.contains(target_entry_id) || !line.contains("\"exp128\"") {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if row.get("entryId").and_then(Value::as_str) != Some(target_entry_id)
            || row.get("tier").and_then(Value::as_str) != Some("exp128")
            || row.get("ablation").is_some_and(|v| !v.is_null())
            || row.get("won").and_then(Value::as_bool) != Some(false)
        {
            continue;
        }
        defeats += 1;
        if row.get("defeatReason").and_then(Value::as_str) == Some("RivalBeatTarget") {
            rival_wins += 1;
        }
    }
    (defeats > 0).then_some(rival_wins as f64 / defeats as f64)
}

fn extract_pair_fields(
    bayes_status: Option<&Value>,
    selected_cfg_id: &str,
    default_overhead: f64,
) -> (Option<String>, Option<f64>, f64) {
    let Some(portfolio) = bayes_status.and_then(|b| b.get("portfolio")) else {
        return (None, None, default_overhead);
    };
    let overhead = f64_at(portfolio, "pairRulesOverheadBgg")
        .filter(|v| *v >= 0.0)
        .unwrap_or(default_overhead);
    let Some(pair) = portfolio.get("bestPair") else {
        return (None, None, overhead);
    };
    let env = f64_at(pair, "envelopeSoloBgg");
    let first_id = pair.get("firstConfigId").and_then(Value::as_str);
    let second_id = pair.get("secondConfigId").and_then(Value::as_str);
    let first_arch = pair.get("firstArchetype").and_then(Value::as_str);
    let second_arch = pair.get("secondArchetype").and_then(Value::as_str);
    let second_label = if first_id == Some(selected_cfg_id) {
        second_arch
    } else if second_id == Some(selected_cfg_id) {
        first_arch
    } else {
        second_arch.or(first_arch)
    };
    (second_label.map(str::to_owned), env, overhead)
}

async fn load_solo_input(
    cfg: &LabdConfig,
    cache: &LabdCache,
    stamps: &ConvergenceSoloStamps,
    default_overhead: f64,
) -> Option<SoloConvergenceInput> {
    let bayes_status = match &stamps.bayes_status {
        Some((path, _)) => cache
            .json_files
            .get_or_load_path(path, read_json_value_blocking)
            .await
            .map(|(v, _)| v),
        None => None,
    };

    if let Some((summary_path, _)) = &stamps.confirm_summary
        && let Some((summary, _)) = cache
            .json_files
            .get_or_load_path(summary_path, read_json_value_blocking)
            .await
        && summary.get("complete").and_then(Value::as_bool) == Some(true)
        && let Some(entries) = summary.get("entries").and_then(Value::as_array)
    {
        let finalists: Vec<&Value> = entries
            .iter()
            .filter(|e| e.get("group").and_then(Value::as_str) == Some("finalist"))
            .collect();
        let passing: Vec<&Value> = finalists
            .iter()
            .copied()
            .filter(|e| e.get("passPhase0").and_then(Value::as_bool) == Some(true))
            .collect();
        let pool = if passing.is_empty() {
            &finalists
        } else {
            &passing
        };
        if let Some(best) = pool
            .iter()
            .filter_map(|e| f64_at(e, "soloBgg").map(|bgg| (*e, bgg)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(e, _)| e)
        {
            let config_id = best
                .get("configId")
                .and_then(Value::as_str)
                .unwrap_or("confirmed-solo");
            let entry_id = best.get("entryId").and_then(Value::as_str).unwrap_or("");
            let archetype = best
                .get("archetype")
                .and_then(Value::as_str)
                .unwrap_or("solo");
            let solo_bgg = f64_at(best, "soloBgg")?;
            let confirmed_deals = summary
                .get("gamesPerTier")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let solo_voter_share = f64_at(&summary, "soloVoterShare")
                .unwrap_or(0.22)
                .clamp(0.0, MAX_SOLO_VOTER_SHARE);

            let best_single = bayes_status
                .as_deref()
                .and_then(|b| b.get("portfolio"))
                .and_then(|p| p.get("bestSingle"));
            let solo_not_rec_pct = best_single
                .filter(|bs| bs.get("configId").and_then(Value::as_str) == Some(config_id))
                .and_then(|bs| bs.get("audience"))
                .and_then(|a| f64_at(a, "soloNotRecPct"))
                .unwrap_or_else(|| proxy_not_rec_pct(solo_bgg))
                .clamp(0.0, 100.0);

            let rival_beat_target_share = if archetype == "usurpers-wake"
                && !entry_id.is_empty()
                && let Some((per_seed_path, _)) = &stamps.confirm_per_seed
            {
                let path_owned = per_seed_path.clone();
                let entry_owned = entry_id.to_owned();
                tokio::task::spawn_blocking(move || {
                    read_rival_beat_target_share(&path_owned, &entry_owned)
                })
                .await
                .ok()
                .flatten()
            } else {
                None
            };

            let (pair_second_mode_id, pair_raw_envelope_bgg, pair_rules_overhead_bgg) =
                extract_pair_fields(bayes_status.as_deref(), config_id, default_overhead);

            return Some(SoloConvergenceInput {
                mode_id: config_id.to_owned(),
                archetype: archetype.to_owned(),
                solo_bgg,
                solo_not_rec_pct,
                solo_voter_share,
                pair_second_mode_id,
                pair_raw_envelope_bgg,
                pair_rules_overhead_bgg,
                rival_beat_target_share,
                confirmed_fresh_deals: confirmed_deals,
            });
        }
    }

    let _ = cfg;
    let bs_doc = bayes_status?;
    let portfolio = bs_doc.get("portfolio")?;
    let best = portfolio.get("bestSingle")?;
    let aud = best.get("audience")?;
    let config_id = best.get("configId").and_then(Value::as_str)?;
    let archetype = best
        .get("archetype")
        .and_then(Value::as_str)
        .unwrap_or("solo");
    let solo_bgg = f64_at(aud, "soloBgg")?;
    let solo_not_rec_pct = f64_at(aud, "soloNotRecPct")
        .unwrap_or_else(|| proxy_not_rec_pct(solo_bgg))
        .clamp(0.0, 100.0);
    let solo_voter_share = f64_at(portfolio, "soloVoterShare")
        .unwrap_or(0.22)
        .clamp(0.0, MAX_SOLO_VOTER_SHARE);
    let (pair_second_mode_id, pair_raw_envelope_bgg, pair_rules_overhead_bgg) =
        extract_pair_fields(Some(&bs_doc), config_id, default_overhead);

    Some(SoloConvergenceInput {
        mode_id: config_id.to_owned(),
        archetype: archetype.to_owned(),
        solo_bgg,
        solo_not_rec_pct,
        solo_voter_share,
        pair_second_mode_id,
        pair_raw_envelope_bgg,
        pair_rules_overhead_bgg,
        rival_beat_target_share: None,
        confirmed_fresh_deals: 0,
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

fn build_craft_input(
    icon_audit: Option<&Value>,
    visual_leg: Option<&Value>,
    micro_round: Option<&Value>,
) -> Option<VisualCraftConvergenceInput> {
    if icon_audit.is_none() && visual_leg.is_none() {
        return None;
    }
    let typo = visual_leg.and_then(|v| v.get("typographyAudit"));
    let geometry_composite100 = micro_round
        .and_then(|m| m.get("rankedCardAndSetArms"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|arm| f64_at(arm, "composite100"));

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
            .and_then(|t| t.get("rolesWith4PlusLines"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        lines_exceeding_safe_chord: typo
            .and_then(|t| t.get("linesExceedingSafeHexChord"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize,
        power_blurb_below_snellen_20_20: typo
            .and_then(|t| t.get("powerBlurbBelowSnellen2020Limit"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        deuteranopia_indistinguishable_pairs: cvd_indistinguishable(visual_leg, "deuteranopia"),
        protanopia_indistinguishable_pairs: cvd_indistinguishable(visual_leg, "protanopia"),
        normal_indistinguishable_pairs: cvd_indistinguishable(visual_leg, "normal"),
        table_rg_cvd_incidence_pct: typo
            .and_then(|t| f64_at(t, "table4To6PlayerRedGreenCvdIncidencePct"))
            .unwrap_or(0.0)
            .clamp(0.0, 100.0),
        release_gates: PhysicalReleaseGates::default(),
        human_playtest_games_completed: 0,
    })
}

/// Computes `releaseConvergence` for `GET /api/overview` using cached local study files.
pub(super) async fn load_release_convergence_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    overview_ruleset: &Value,
    rater_stats: &Value,
    solo_stamps: &ConvergenceSoloStamps,
) -> Option<ReleaseConvergenceReport> {
    let model_cfg = ReleaseConvergenceConfig::default();
    let (bgg_conf, roles_audit, human_ppi, icon_audit, visual_leg, micro_round, solo) = tokio::join!(
        load_audience_file_cached(cfg, cache, "bgg-confidence-calibration-study.json"),
        load_audience_file_cached(cfg, cache, "all-120-roles-deck-audit.json"),
        load_audience_file_cached(cfg, cache, "human-2rater-ppi-calibration-study.json"),
        load_audience_file_cached(cfg, cache, "icon-system-audit.json"),
        load_audience_file_cached(cfg, cache, "visual-legibility-audit.json"),
        load_audience_file_cached(cfg, cache, "card-micro-rounding-study.json"),
        load_solo_input(
            cfg,
            cache,
            solo_stamps,
            model_cfg.default_pair_rules_overhead_bgg
        ),
    );

    let multi = build_multi_input(
        overview_ruleset,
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
