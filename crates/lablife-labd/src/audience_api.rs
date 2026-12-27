//! Audience calibration, Role Studio, Human Role Rater (via `lablife-jury`), browser state
//! backup, and Icon Studio endpoints.

use crate::cache::{LabdCache, read_json_value_blocking, resolve_candidate};
use crate::config::{LabdConfig, read_json_with_stat, write_json_atomic_with_backup};
use crate::error::{LabdError, LabdResult};
use crate::icon_api::{load_overview_icon_summary, load_overview_icon_summary_cached};
use axum::body::Bytes;
use jiff::Timestamp;
use lablife_audience::BggCqrModelV3;
use lablife_jury::{
    HumanRoleRatingsStore, UpsertHumanRatingInput, normalize_rater_slug,
    remove_human_role_rating, upsert_human_role_rating,
};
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
    let confidence = load_audience_file_cached(cfg, cache, "bgg-confidence-calibration-study.json")
        .await
        .map(|(v, _, _)| v);
    let cohorts = load_audience_file_cached(cfg, cache, "bgg-cohorts.json")
        .await
        .map(|(v, _, _)| v);
    let category = load_audience_file_cached(cfg, cache, "role-category-calibration-study.json")
        .await
        .map(|(v, _, _)| v);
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
    let confidence = load_audience_file(cfg, "bgg-confidence-calibration-study.json")
        .map(|(v, _, _)| v);
    let cohorts = load_audience_file(cfg, "bgg-cohorts.json").map(|(v, _, _)| v);
    let category = load_audience_file(cfg, "role-category-calibration-study.json")
        .map(|(v, _, _)| v);
    assemble_rules_calibration_data(
        confidence.as_ref(),
        cohorts.as_ref(),
        category.as_ref(),
        cqr_model,
        model_name,
        generated_at,
    )
}

fn trim_wr_options(raw_opts: Option<&Value>, rec_num: Option<&Value>, max_non_pinned: usize) -> Value {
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
                        out.insert("options".to_owned(), trim_wr_options(obj.get("options"), rec, 12));
                        if obj.get("priorOptions").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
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
) -> Value {
    json!({
        "audit": audit,
        "auditSource": audit_source,
        "writersRoom": writers_room,
        "writersRoomMtime": writers_room_mtime,
        "setGradient": set_grad,
        "workingBaselineAudit": wb,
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
    let stamps: Vec<_> = ROLE_STUDIO_FILENAMES
        .iter()
        .map(|name| {
            let cands = cfg.audience_candidate_paths(name);
            resolve_candidate(&cands).map(|(_, p, st, _)| (p, st))
        })
        .collect();
    if let Some(bytes) = cache.get_role_studio_bytes(&stamps) {
        return bytes;
    }
    let audit = load_audience_file_cached(cfg, cache, "all-120-roles-deck-audit.json").await;
    let wr_cands = cfg.audience_candidate_paths("role-writers-room-32.json");
    let wr = cache
        .writers_room
        .get_or_load_candidates("role-writers-room-32.json", &wr_cands, |path| {
            Some(project_writers_room(&read_json_value_blocking(path)?))
        })
        .await;
    let set_grad = load_audience_file_cached(cfg, cache, "deck-set-gradient-study.json").await;
    let wb = load_audience_file_cached(cfg, cache, "working-baseline-v1-audit.json").await;
    let ext = load_audience_file_cached(cfg, cache, "bgg-external-published-decks-backtest.json").await;
    let fat = load_audience_file_cached(cfg, cache, "longitudinal-5game-fatigue-study.json").await;
    let rank = load_audience_file_cached(cfg, cache, "role-card-ranking-calibration-study.json").await;
    let cat = load_audience_file_cached(cfg, cache, "role-category-calibration-study.json").await;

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
    );
    let bytes = Bytes::from(serde_json::to_vec(&payload).unwrap_or_else(|_| b"{}".to_vec()));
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
    )
}

/// `POST /api/roles/browser-state`
pub fn save_role_browser_state(cfg: &LabdConfig, payload: &Value) -> LabdResult<Value> {
    let Some(obj) = payload.as_object() else {
        return Err(LabdError::BadRequest("invalid browser state payload".to_owned()));
    };
    let get_map = |k: &str| obj.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
    let chosen_option = get_map("chosenOption");
    let chosen_flat = get_map("chosenFlatName");
    let custom_print = get_map("customPrint");
    let queued_map = get_map("queuedMap");

    let incoming_chosen = chosen_option.len();
    if incoming_chosen + chosen_flat.len() + custom_print.len() + queued_map.len() == 0 {
        return Ok(json!({ "ok": true, "skippedEmpty": true }));
    }

    let target = cfg.role_browser_state_path();
    let backup = cfg.role_browser_state_backup_path();
    if let Some((existing, _, _)) = read_json_with_stat(&target) {
        let existing_count = existing.get("chosenOption").and_then(Value::as_object).map_or(0, Map::len);
        if existing_count >= 6 && incoming_chosen <= (existing_count * 3) / 10 {
            return Ok(json!({ "ok": true, "skippedClobber": true, "path": target.display().to_string() }));
        }
    }

    let doc = json!({
        "savedAt": Timestamp::now().to_string(),
        "filter": obj.get("filter").and_then(Value::as_str),
        "sort": obj.get("sort").and_then(Value::as_str),
        "query": obj.get("query").and_then(Value::as_str),
        "viewMode": obj.get("viewMode").and_then(Value::as_str),
        "chosenOption": chosen_option,
        "chosenFlatName": chosen_flat,
        "customPrint": custom_print,
        "queuedMap": queued_map,
    });
    write_json_atomic_with_backup(&target, &backup, &doc)?;
    Ok(json!({ "ok": true, "path": target.display().to_string() }))
}

fn load_ratings_store(cfg: &LabdConfig) -> HumanRoleRatingsStore {
    let path = cfg.ratings_store_path();
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<HumanRoleRatingsStore>(&s).ok())
        .unwrap_or_else(|| HumanRoleRatingsStore {
            version: 1,
            updated_at: String::new(),
            ratings: Vec::new(),
        })
}

/// Zero-clone rater summary stats for `/api/overview`.
pub async fn load_rater_overview_stats_cached(cfg: &LabdConfig, cache: &LabdCache) -> Value {
    let pool = load_audience_file_cached(cfg, cache, "human-role-calibration-pool.json").await;
    let store = load_ratings_store(cfg);
    let raters: std::collections::HashSet<&str> =
        store.ratings.iter().map(|r| r.rater_slug.as_str()).collect();
    let pool_size = pool
        .as_ref()
        .and_then(|(p, _, _)| p.get("roles"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    json!({
        "poolSize": pool_size,
        "totalRatings": store.ratings.len(),
        "ratersCount": raters.len(),
        "updatedAt": store.updated_at,
    })
}

/// `GET /api/roles/rater` (cached calibration pool via `LabdCache`).
pub async fn load_human_role_rater_bundle_cached(cfg: &LabdConfig, cache: &LabdCache) -> Value {
    let pool = load_audience_file_cached(cfg, cache, "human-role-calibration-pool.json").await;
    json!({ "pool": pool.as_ref().map(|(v, _, _)| v.as_ref()), "store": load_ratings_store(cfg) })
}

/// `GET /api/roles/rater`
#[must_use]
pub fn load_human_role_rater_bundle(cfg: &LabdConfig) -> Value {
    let pool = load_audience_file(cfg, "human-role-calibration-pool.json").map(|(v, _, _)| v);
    json!({ "pool": pool, "store": load_ratings_store(cfg) })
}

/// `POST /api/roles/rater`
pub fn save_human_role_rating(cfg: &LabdConfig, input: &Value) -> LabdResult<Value> {
    let rater_name = input
        .get("raterName")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing raterName".to_owned()))?;
    let role_key = input
        .get("roleKey")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing roleKey".to_owned()))?;
    let card_id = input
        .get("cardId")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing cardId".to_owned()))?;
    let flat_name = input
        .get("flatName")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing flatName".to_owned()))?;
    let rating = input
        .get("rating1To5")
        .and_then(Value::as_u64)
        .and_then(|v| u8::try_from(v).ok())
        .ok_or_else(|| LabdError::BadRequest("rating1To5 must be 1..=5".to_owned()))?;
    let response_ms = input.get("responseMs").and_then(Value::as_u64);
    let now_iso = Timestamp::now().to_string();

    let current = load_ratings_store(cfg);
    let next = upsert_human_role_rating(
        &current,
        &UpsertHumanRatingInput {
            rater_name,
            role_key,
            card_id,
            flat_name,
            rating1_to5: rating,
            response_ms,
            now_iso: &now_iso,
        },
    )
    .map_err(|e| LabdError::BadRequest(e.to_string()))?;

    write_json_atomic_with_backup(&cfg.ratings_store_path(), &cfg.ratings_backup_path(), &next)?;

    let slug = normalize_rater_slug(rater_name);
    let entry = next
        .ratings
        .iter()
        .find(|r| r.rater_slug == slug && r.role_key == role_key)
        .cloned();
    Ok(json!({ "store": next, "entry": entry }))
}

/// `DELETE /api/roles/rater`
pub fn delete_human_role_rating(cfg: &LabdConfig, input: &Value) -> LabdResult<Value> {
    let rater_name = input
        .get("raterName")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing raterName".to_owned()))?;
    let role_key = input
        .get("roleKey")
        .and_then(Value::as_str)
        .ok_or_else(|| LabdError::BadRequest("missing roleKey".to_owned()))?;
    let now_iso = Timestamp::now().to_string();

    let current = load_ratings_store(cfg);
    let next = remove_human_role_rating(&current, rater_name, role_key, &now_iso);
    write_json_atomic_with_backup(&cfg.ratings_store_path(), &cfg.ratings_backup_path(), &next)?;
    Ok(json!({ "store": next }))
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
    let ranked = audit.and_then(|a| a.get("ranked120")).and_then(Value::as_array);
    let scores: Vec<f64> = ranked
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("deckComposite100").and_then(Value::as_f64))
        .collect();
    let mean_score = (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / (scores.len() as f64));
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
    let audit = load_audience_file_cached(cfg, cache, "all-120-roles-deck-audit.json")
        .await
        .map(|(v, _, _)| v);
    let wb = load_audience_file_cached(cfg, cache, "working-baseline-v1-audit.json")
        .await
        .map(|(v, _, _)| v);
    let backup = load_audience_file_cached(cfg, cache, "user-role-selections-live.json")
        .await
        .map(|(v, _, _)| v);
    let icons = load_overview_icon_summary_cached(cfg, cache).await;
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
    assemble_overview_audience_summary(
        audit.as_ref(),
        wb.as_ref(),
        backup.as_ref(),
        icons.as_ref(),
    )
}
