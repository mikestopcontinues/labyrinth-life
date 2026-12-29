//! Audience calibration, Role Studio, Human Role Rater (via `lablife-jury`), browser state
//! backup, and Icon Studio endpoints.

use super::deck_tiles::{
    CanonicalTileLoops, load_canonical_tile_loops, load_canonical_tile_loops_async,
    stat_canonical_tile_loops,
};
use super::icon::{load_overview_icon_summary, load_overview_icon_summary_cached};
pub use super::rater::{
    delete_human_role_rating, delete_human_role_rating_cached, load_human_role_rater_bundle,
    load_human_role_rater_bundle_cached, load_rater_overview_stats_cached, save_human_role_rating,
    save_human_role_rating_cached, save_role_browser_state,
};
use super::role_health::{RoleHealthRequest, compute_role_deck_health};
use crate::cache::{LabdCache, read_json_value_blocking, resolve_candidate};
use crate::config::LabdConfig;
use axum::body::Bytes;
use lablife_audience::BggCqrModelV3;
use serde_json::{Map, Value, json};
use std::sync::Arc;

pub(crate) fn load_audience_file(
    cfg: &LabdConfig,
    filename: &str,
) -> Option<(Value, &'static str, String)> {
    cfg.load_audience_json(filename)
}

pub(crate) async fn load_audience_file_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    filename: &str,
) -> Option<(Arc<Value>, &'static str, String)> {
    let candidates = cfg.audience_candidate_paths(filename);
    cache
        .json_files
        .get_or_load_candidates(filename, &candidates, read_json_value_blocking)
        .await
}

pub(crate) fn pick_fields(obj: &Map<String, Value>, fields: &[&str]) -> Map<String, Value> {
    let mut out = Map::new();
    for &f in fields {
        if let Some(v) = obj.get(f) {
            out.insert(f.to_owned(), v.clone());
        }
    }
    out
}

fn assemble_rules_calibration_data(
    confidence: Option<&Value>,
    cohorts: Option<&Value>,
    category: Option<&Value>,
    cqr_model: Option<&BggCqrModelV3>,
    model_name: Option<&str>,
    generated_at: Option<String>,
) -> Value {
    let stage1 = confidence.and_then(|c| c.get("stage1Calibration"));
    let stage2a = confidence.and_then(|c| c.get("stage2ASensitivity"));

    let mut benchmarks: Vec<Value> = stage1
        .and_then(|s| s.get("groupedCvBenchmarks"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(oracle) = stage1.and_then(|s| s.get("postLaunchReviewResidualOracle"))
        && oracle.is_object()
    {
        benchmarks.push(oracle.clone());
    }

    let cqr_summary = cqr_model.map(|m| {
        json!({
            "corpusSize": m.corpus_size,
            "transferCatalogSize": m.transfer_catalog_size,
            "standaloneCompetitiveCount": m.standalone_competitive_count,
            "reviewsCount": m.within_game_review_model.total_substantive_comments,
            "ratingsDemeaned": m.within_game_review_model.total_ratings_demeaned,
            "cvPearsonR": m.cv_pearson_r,
            "cvRSquared": m.cv_r_squared,
            "oofCoverage80Pct": m.oof_coverage_80_pct,
            "oofCoverage90Pct": m.oof_coverage_90_pct,
            "reviewBetas": {
                "apDowntime": m.within_game_review_model.ap_downtime_beta,
                "chaosRandom": m.within_game_review_model.chaos_random_beta,
                "ruleClutter": m.within_game_review_model.rule_clutter_beta,
                "flatToothless": m.within_game_review_model.flat_toothless_beta,
                "takeThatMean": m.within_game_review_model.take_that_mean_beta,
                "visualPraise": m.within_game_review_model.visual_praise_beta,
                "agencyCombo": m.within_game_review_model.agency_combo_beta,
                "goodChaosFun": m.within_game_review_model.good_chaos_fun_beta,
            }
        })
    });

    json!({
        "modelName": model_name,
        "generatedAt": cqr_model.map(|m| m.generated_at.clone()).or(generated_at),
        "cqrCalibrationSummary": cqr_summary,
        "rulesCalibration": {
            "corpusSummary": stage1.and_then(|s| s.get("corpusSummary")).cloned(),
            "groupedCvBenchmarks": benchmarks,
            "conformalCoverageAudit": stage1
                .and_then(|s| s.get("conformalCoverageAudit"))
                .cloned()
                .unwrap_or_else(|| json!([])),
            "rankStability": stage2a.and_then(|s| s.get("rankStability")).cloned(),
            "cohorts": cohorts
                .and_then(|c| c.get("cohorts"))
                .cloned()
                .unwrap_or_else(|| json!([])),
            "coalitionWeights": category
                .and_then(|c| c.get("methodology"))
                .and_then(|m| m.get("coalitionWeights"))
                .cloned(),
            "bggEmpiricalCorpus": category
                .and_then(|c| c.get("methodology"))
                .and_then(|m| m.get("bggEmpiricalCorpus"))
                .cloned(),
        },
    })
}

/// `GET /api/rules/calibration` (cached via `LabdCache`).
pub async fn load_rules_calibration_data_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<&BggCqrModelV3>,
    model_name: Option<&str>,
    generated_at: Option<String>,
) -> Value {
    let (confidence, cohorts, category) = tokio::join!(
        load_audience_file_cached(cfg, cache, "bgg-confidence-calibration-study.json"),
        load_audience_file_cached(cfg, cache, "bgg-cohorts.json"),
        load_audience_file_cached(cfg, cache, "role-category-calibration-study.json"),
    );
    let confidence = confidence.map(|(v, _, _)| v);
    let cohorts = cohorts.map(|(v, _, _)| v);
    let category = category.map(|(v, _, _)| v);
    assemble_rules_calibration_data(
        confidence.as_deref(),
        cohorts.as_deref(),
        category.as_deref(),
        cqr_model,
        model_name,
        generated_at,
    )
}

/// `GET /api/rules/calibration`
#[must_use]
pub fn load_rules_calibration_data(
    cfg: &LabdConfig,
    cqr_model: Option<&BggCqrModelV3>,
    model_name: Option<&str>,
    generated_at: Option<String>,
) -> Value {
    let confidence =
        load_audience_file(cfg, "bgg-confidence-calibration-study.json").map(|(v, _, _)| v);
    let cohorts = load_audience_file(cfg, "bgg-cohorts.json").map(|(v, _, _)| v);
    let category =
        load_audience_file(cfg, "role-category-calibration-study.json").map(|(v, _, _)| v);
    assemble_rules_calibration_data(
        confidence.as_ref(),
        cohorts.as_ref(),
        category.as_ref(),
        cqr_model,
        model_name,
        generated_at,
    )
}

fn trim_wr_options(
    raw_opts: Option<&Value>,
    rec_num: Option<&Value>,
    max_non_pinned: usize,
) -> Value {
    let Some(arr) = raw_opts.and_then(Value::as_array) else {
        return json!([]);
    };
    let mut pinned = Vec::new();
    let mut rest = Vec::new();
    for item in arr {
        let is_pin = item.get("isOriginal").and_then(Value::as_bool) == Some(true)
            || item.get("isUserCustom").and_then(Value::as_bool) == Some(true)
            || item
                .get("isCoordinateAscentOptimal")
                .and_then(Value::as_bool)
                == Some(true)
            || (rec_num.is_some() && item.get("optionNumber") == rec_num);
        if is_pin {
            pinned.push(item.clone());
        } else {
            rest.push(item.clone());
        }
    }
    rest.sort_by(|a, b| {
        let sa = a
            .get("composite100")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NEG_INFINITY);
        let sb = b
            .get("composite100")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NEG_INFINITY);
        sb.total_cmp(&sa)
    });
    pinned.extend(rest.into_iter().take(max_non_pinned));
    Value::Array(pinned)
}

pub(crate) fn project_writers_room_opt(raw: Option<&Value>) -> Option<Value> {
    raw.map(project_writers_room)
}

fn project_writers_room(raw: &Value) -> Value {
    let proj_list = |key: &str| -> Vec<Value> {
        raw.get(key)
            .and_then(Value::as_array)
            .map_or_default(|cards| {
                cards
                    .iter()
                    .filter_map(|c| {
                        let obj = c.as_object()?;
                        let mut out = pick_fields(
                            obj,
                            &[
                                "id",
                                "deckRank",
                                "originalDeckComposite100",
                                "recommendedOptionNumber",
                                "bestNewComposite100",
                                "bestDeltaVsOriginal100",
                            ],
                        );
                        let rec = obj.get("recommendedOptionNumber");
                        out.insert(
                            "options".to_owned(),
                            trim_wr_options(obj.get("options"), rec, 12),
                        );
                        if obj
                            .get("priorOptions")
                            .and_then(Value::as_array)
                            .is_some_and(|a| !a.is_empty())
                        {
                            out.insert(
                                "priorOptions".to_owned(),
                                trim_wr_options(obj.get("priorOptions"), rec, 4),
                            );
                        }
                        Some(Value::Object(out))
                    })
                    .collect()
            })
    };
    let mut out = json!({
        "generatedAt": raw.get("generatedAt").cloned(),
        "cards": proj_list("cards"),
        "priorClinicCards": proj_list("priorClinicCards"),
    });
    if let Some(so) = raw.get("setOptimization")
        && let Some(m) = out.as_object_mut()
    {
        m.insert("setOptimization".to_owned(), so.clone());
    }
    out
}

const ROLE_STUDIO_FILENAMES: [&str; 8] = [
    "all-120-roles-deck-audit.json",
    "role-writers-room-32.json",
    "deck-set-gradient-study.json",
    "working-baseline-v1-audit.json",
    "bgg-external-published-decks-backtest.json",
    "longitudinal-5game-fatigue-study.json",
    "role-card-ranking-calibration-study.json",
    "role-category-calibration-study.json",
];

fn project_category_calibration(v: &Value) -> Value {
    let mut out = v.as_object().cloned().unwrap_or_default();
    if let Some(rel) = v
        .get("fullCorpus1163SevenToneReliability")
        .and_then(Value::as_object)
    {
        out.insert(
            "reliability".to_owned(),
            Value::Object(pick_fields(
                rel,
                &[
                    "totalUniqueRolesClassified",
                    "fleissKappa",
                    "pairwiseAgreementPct",
                ],
            )),
        );
    }
    Value::Object(out)
}

#[allow(clippy::too_many_arguments)]
fn build_role_studio_payload(
    audit: Option<&Value>,
    audit_source: &str,
    writers_room: Option<&Value>,
    writers_room_mtime: Option<&str>,
    set_grad: Option<&Value>,
    wb: Option<&Value>,
    ext: Option<&Value>,
    fat: Option<&Value>,
    rank: Option<&Value>,
    cat: Option<&Value>,
    canonical_tile_loops: Option<&CanonicalTileLoops>,
) -> Value {
    let initial_deck_health = compute_role_deck_health(
        audit,
        writers_room,
        set_grad,
        wb,
        &RoleHealthRequest::default(),
    );
    json!({
        "audit": audit,
        "auditSource": audit_source,
        "writersRoom": writers_room,
        "writersRoomMtime": writers_room_mtime,
        "setGradient": set_grad,
        "workingBaselineAudit": wb,
        "initialDeckHealth": initial_deck_health,
        "canonicalTileLoops": canonical_tile_loops,
        "roleStudies": {
            "externalBacktest": ext,
            "longitudinalFatigue": fat,
            "cardRanking": rank,
            "categoryCalibration": cat.map(project_category_calibration),
        },
    })
}

/// `GET /api/roles/studio` returning stat-validated cached JSON `Bytes` (parses & projects the
/// 4.0 MB writers-room JSON on `spawn_blocking` only on cold miss or file change).
pub async fn load_role_studio_bytes_cached(cfg: &LabdConfig, cache: &LabdCache) -> Bytes {
    let mut stamps: Vec<_> = ROLE_STUDIO_FILENAMES
        .iter()
        .map(|name| {
            let cands = cfg.audience_candidate_paths(name);
            resolve_candidate(&cands).map(|(_, p, st, _)| (p, st))
        })
        .collect();
    stamps.push(stat_canonical_tile_loops(cfg));
    if let Some(bytes) = cache.get_role_studio_bytes(&stamps) {
        return bytes;
    }
    let tile_loops = load_canonical_tile_loops_async(cfg).await;
    let (audit, wr, set_grad, wb, ext, fat, rank, cat) = tokio::join!(
        load_audience_file_cached(cfg, cache, "all-120-roles-deck-audit.json"),
        async {
            let wr_cands = cfg.audience_candidate_paths("role-writers-room-32.json");
            cache
                .writers_room
                .get_or_load_candidates("role-writers-room-32.json", &wr_cands, |path| {
                    Some(project_writers_room(&read_json_value_blocking(path)?))
                })
                .await
        },
        load_audience_file_cached(cfg, cache, "deck-set-gradient-study.json"),
        load_audience_file_cached(cfg, cache, "working-baseline-v1-audit.json"),
        load_audience_file_cached(cfg, cache, "bgg-external-published-decks-backtest.json"),
        load_audience_file_cached(cfg, cache, "longitudinal-5game-fatigue-study.json"),
        load_audience_file_cached(cfg, cache, "role-card-ranking-calibration-study.json"),
        load_audience_file_cached(cfg, cache, "role-category-calibration-study.json"),
    );

    let bytes = tokio::task::spawn_blocking(move || {
        let payload = build_role_studio_payload(
            audit.as_ref().map(|(v, _, _)| v.as_ref()),
            audit.as_ref().map_or("missing", |(_, src, _)| *src),
            wr.as_ref().map(|(v, _, _)| v.as_ref()),
            wr.as_ref().map(|(_, _, iso)| iso.as_str()),
            set_grad.as_ref().map(|(v, _, _)| v.as_ref()),
            wb.as_ref().map(|(v, _, _)| v.as_ref()),
            ext.as_ref().map(|(v, _, _)| v.as_ref()),
            fat.as_ref().map(|(v, _, _)| v.as_ref()),
            rank.as_ref().map(|(v, _, _)| v.as_ref()),
            cat.as_ref().map(|(v, _, _)| v.as_ref()),
            tile_loops.as_deref(),
        );
        Bytes::from(serde_json::to_vec(&payload).unwrap_or_else(|_| b"{}".to_vec()))
    })
    .await
    .unwrap_or_else(|_| Bytes::from_static(b"{}"));
    cache.set_role_studio_bytes(stamps, bytes.clone());
    bytes
}

/// `GET /api/roles/studio`
#[must_use]
pub fn load_role_studio_data(cfg: &LabdConfig) -> Value {
    let audit = load_audience_file(cfg, "all-120-roles-deck-audit.json");
    let wr = load_audience_file(cfg, "role-writers-room-32.json");
    let wr_proj = wr.as_ref().map(|(v, _, _)| project_writers_room(v));
    let set_grad = load_audience_file(cfg, "deck-set-gradient-study.json");
    let wb = load_audience_file(cfg, "working-baseline-v1-audit.json");
    let ext = load_audience_file(cfg, "bgg-external-published-decks-backtest.json");
    let fat = load_audience_file(cfg, "longitudinal-5game-fatigue-study.json");
    let rank = load_audience_file(cfg, "role-card-ranking-calibration-study.json");
    let cat = load_audience_file(cfg, "role-category-calibration-study.json");
    let tile_loops = load_canonical_tile_loops(cfg);
    build_role_studio_payload(
        audit.as_ref().map(|(v, _, _)| v),
        audit.as_ref().map_or("missing", |(_, src, _)| *src),
        wr_proj.as_ref(),
        wr.as_ref().map(|(_, _, iso)| iso.as_str()),
        set_grad.as_ref().map(|(v, _, _)| v),
        wb.as_ref().map(|(v, _, _)| v),
        ext.as_ref().map(|(v, _, _)| v),
        fat.as_ref().map(|(v, _, _)| v),
        rank.as_ref().map(|(v, _, _)| v),
        cat.as_ref().map(|(v, _, _)| v),
        tile_loops.as_deref(),
    )
}

fn extract_role_tier_counts(audit: &Value) -> Option<Value> {
    if let Some(tc) = audit.get("tierCounts").and_then(Value::as_object)
        && !tc.is_empty()
    {
        return Some(Value::Object(tc.clone()));
    }
    let summary = audit.get("summary")?.as_object()?;
    let mut out = Map::new();
    for (src_key, dst_key) in [
        ("topClassicsCount", "top_classic"),
        ("solidKeepersCount", "solid_keeper"),
        ("borderlinePolishCount", "borderline"),
        ("consensusIterateCount", "iterate"),
    ] {
        if let Some(n) = summary.get(src_key).and_then(Value::as_u64) {
            out.insert(dst_key.to_owned(), Value::from(n));
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

fn extract_working_baseline_objective(wb: &Value) -> Option<f64> {
    wb.get("workingBaselineObjective")
        .and_then(|o| o.get("totalObjective100"))
        .and_then(Value::as_f64)
        .or_else(|| {
            wb.get("summary")
                .and_then(|s| s.get("totalDeckObjective100"))
                .and_then(Value::as_f64)
        })
}

fn assemble_overview_audience_summary(
    audit: Option<&Value>,
    wb: Option<&Value>,
    backup: Option<&Value>,
    icons: Option<&Value>,
) -> Value {
    let ranked = audit
        .and_then(|a| a.get("ranked120"))
        .and_then(Value::as_array);
    let scores: Vec<f64> = ranked
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("deckComposite100").and_then(Value::as_f64))
        .collect();
    let mean_score =
        (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / (scores.len() as f64));
    let obj_count = |k: &str, pred: fn(&Value) -> bool| {
        backup
            .and_then(|b| b.get(k))
            .and_then(Value::as_object)
            .map_or(0, |m| m.values().filter(|v| pred(v)).count())
    };
    json!({
        "roles": {
            "totalCards": ranked.map_or(120, Vec::len),
            "meanScore": mean_score,
            "tierCounts": audit.and_then(extract_role_tier_counts),
            "workingBaselineObjective": wb.and_then(extract_working_baseline_objective),
            "backupEditedCount": obj_count("chosenOption", |v| v.as_f64().is_some_and(|n| n > 0.0)),
            "backupCustomCount": backup.and_then(|b| b.get("customPrint")).and_then(Value::as_object).map_or(0, Map::len),
            "backupQueuedCount": obj_count("queuedMap", |v| v.as_bool() == Some(true)),
            "backupSavedAt": backup.and_then(|b| b.get("savedAt")).cloned(),
        },
        "icons": icons,
    })
}

/// Overview audience summary backed by `LabdCache`.
pub async fn load_overview_audience_summary_cached(cfg: &LabdConfig, cache: &LabdCache) -> Value {
    let (audit, wb, backup, icons) = tokio::join!(
        load_audience_file_cached(cfg, cache, "all-120-roles-deck-audit.json"),
        load_audience_file_cached(cfg, cache, "working-baseline-v1-audit.json"),
        load_audience_file_cached(cfg, cache, "user-role-selections-live.json"),
        load_overview_icon_summary_cached(cfg, cache),
    );
    let audit = audit.map(|(v, _, _)| v);
    let wb = wb.map(|(v, _, _)| v);
    let backup = backup.map(|(v, _, _)| v);
    assemble_overview_audience_summary(
        audit.as_deref(),
        wb.as_deref(),
        backup.as_deref(),
        icons.as_ref(),
    )
}

/// Overview audience summary matching `loadOverviewAudienceSummary`.
#[must_use]
pub fn load_overview_audience_summary(cfg: &LabdConfig) -> Value {
    let audit = load_audience_file(cfg, "all-120-roles-deck-audit.json").map(|(v, _, _)| v);
    let wb = load_audience_file(cfg, "working-baseline-v1-audit.json").map(|(v, _, _)| v);
    let backup = load_audience_file(cfg, "user-role-selections-live.json").map(|(v, _, _)| v);
    let icons = load_overview_icon_summary(cfg);
    assemble_overview_audience_summary(audit.as_ref(), wb.as_ref(), backup.as_ref(), icons.as_ref())
}
