//! Audience calibration, Role Studio, Human Role Rater (via `lablife-jury`), browser state
//! backup, and Icon Studio endpoints.

use crate::config::{LabdConfig, read_json_with_stat, safe_resolve, write_json_atomic};
use crate::error::{LabdError, LabdResult};
use jiff::Timestamp;
use lablife_audience::BggCqrModelV3;
use lablife_jury::{
    HumanRoleRatingsStore, UpsertHumanRatingInput, normalize_rater_slug,
    remove_human_role_rating, upsert_human_role_rating,
};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

fn load_audience_file(cfg: &LabdConfig, filename: &str) -> Option<(Value, &'static str, String)> {
    // 1. Live drop dir (`data_dir/audience/<file>` then `data_dir/<file>`)
    for rel in [format!("audience/{filename}"), filename.to_owned()] {
        if let Some(p) = safe_resolve(&cfg.data_dir, &rel)
            && let Some((v, _, iso)) = read_json_with_stat(&p)
        {
            return Some((v, "drop", iso));
        }
    }
    // 2. Repo-tracked `data/audience/<file>`
    if let Some(p) = safe_resolve(&cfg.repo_audience_dir(), filename)
        && let Some((v, _, iso)) = read_json_with_stat(&p)
    {
        return Some((v, "drop", iso));
    }
    // 3. Dedicated `LLLAB_AUDIENCE_DATA_DIR`
    if let Some(p) = safe_resolve(&cfg.audience_dir, filename)
        && let Some((v, _, iso)) = read_json_with_stat(&p)
    {
        return Some((v, "sims-worktree", iso));
    }
    None
}

fn pick_fields(obj: &Map<String, Value>, fields: &[&str]) -> Map<String, Value> {
    let mut out = Map::new();
    for &f in fields {
        if let Some(v) = obj.get(f) {
            out.insert(f.to_owned(), v.clone());
        }
    }
    out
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

    let stage1 = confidence.as_ref().and_then(|c| c.get("stage1Calibration"));
    let stage2a = confidence.as_ref().and_then(|c| c.get("stage2ASensitivity"));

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
                .as_ref()
                .and_then(|c| c.get("cohorts"))
                .cloned()
                .unwrap_or_else(|| json!([])),
            "coalitionWeights": category
                .as_ref()
                .and_then(|c| c.get("methodology"))
                .and_then(|m| m.get("coalitionWeights"))
                .cloned(),
            "bggEmpiricalCorpus": category
                .as_ref()
                .and_then(|c| c.get("methodology"))
                .and_then(|m| m.get("bggEmpiricalCorpus"))
                .cloned(),
        },
    })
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

/// `GET /api/roles/studio`
#[must_use]
pub fn load_role_studio_data(cfg: &LabdConfig) -> Value {
    let audit = load_audience_file(cfg, "all-120-roles-deck-audit.json");
    let wr = load_audience_file(cfg, "role-writers-room-32.json");
    let set_grad = load_audience_file(cfg, "deck-set-gradient-study.json");
    let wb = load_audience_file(cfg, "working-baseline-v1-audit.json");
    let ext = load_audience_file(cfg, "bgg-external-published-decks-backtest.json");
    let fat = load_audience_file(cfg, "longitudinal-5game-fatigue-study.json");
    let rank = load_audience_file(cfg, "role-card-ranking-calibration-study.json");
    let cat = load_audience_file(cfg, "role-category-calibration-study.json");

    let cat_proj = cat.as_ref().map(|(v, _, _)| {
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
    });

    json!({
        "audit": audit.as_ref().map(|(v, _, _)| v),
        "auditSource": audit.as_ref().map_or("missing", |(_, src, _)| *src),
        "writersRoom": wr.as_ref().map(|(v, _, _)| project_writers_room(v)),
        "writersRoomMtime": wr.as_ref().map(|(_, _, iso)| iso),
        "setGradient": set_grad.as_ref().map(|(v, _, _)| v),
        "workingBaselineAudit": wb.as_ref().map(|(v, _, _)| v),
        "roleStudies": {
            "externalBacktest": ext.as_ref().map(|(v, _, _)| v),
            "longitudinalFatigue": fat.as_ref().map(|(v, _, _)| v),
            "cardRanking": rank.as_ref().map(|(v, _, _)| v),
            "categoryCalibration": cat_proj,
        },
    })
}

/// `POST /api/roles/browser-state`
pub fn save_role_browser_state(cfg: &LabdConfig, payload: &Value) -> LabdResult<Value> {
    let Some(obj) = payload.as_object() else {
        return Err(LabdError::BadRequest("invalid browser state payload".to_owned()));
    };
    let chosen_option = obj
        .get("chosenOption")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let chosen_flat = obj
        .get("chosenFlatName")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let custom_print = obj
        .get("customPrint")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let queued_map = obj
        .get("queuedMap")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let incoming_chosen = chosen_option.len();
    if incoming_chosen + chosen_flat.len() + custom_print.len() + queued_map.len() == 0 {
        return Ok(json!({ "ok": true, "skippedEmpty": true }));
    }

    let audience_dir = cfg.data_dir.join("audience");
    let target = audience_dir.join("user-role-selections-live.json");
    if let Some((existing, _, _)) = read_json_with_stat(&target) {
        let existing_count = existing
            .get("chosenOption")
            .and_then(Value::as_object)
            .map_or(0, Map::len);
        if existing_count >= 6 && incoming_chosen <= (existing_count * 3) / 10 {
            return Ok(json!({
                "ok": true,
                "skippedClobber": true,
                "path": target.display().to_string(),
            }));
        }
        let _ = std::fs::copy(&target, audience_dir.join("user-role-selections-live.bak.json"));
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
    write_json_atomic(&target, &doc)?;
    Ok(json!({ "ok": true, "path": target.display().to_string() }))
}

fn load_ratings_store(cfg: &LabdConfig) -> HumanRoleRatingsStore {
    let path = cfg.data_dir.join("audience/human-role-ratings.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<HumanRoleRatingsStore>(&s).ok())
        .unwrap_or_else(|| HumanRoleRatingsStore {
            version: 1,
            updated_at: String::new(),
            ratings: Vec::new(),
        })
}

/// `GET /api/roles/rater`
#[must_use]
pub fn load_human_role_rater_bundle(cfg: &LabdConfig) -> Value {
    let pool = load_audience_file(cfg, "human-role-calibration-pool.json").map(|(v, _, _)| v);
    let store = load_ratings_store(cfg);
    json!({
        "pool": pool,
        "store": store,
    })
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

    let aud_dir = cfg.data_dir.join("audience");
    let target = aud_dir.join("human-role-ratings.json");
    if target.exists() {
        let _ = std::fs::copy(&target, aud_dir.join("human-role-ratings.bak.json"));
    }
    write_json_atomic(&target, &next)?;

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
    let aud_dir = cfg.data_dir.join("audience");
    let target = aud_dir.join("human-role-ratings.json");
    if target.exists() {
        let _ = std::fs::copy(&target, aud_dir.join("human-role-ratings.bak.json"));
    }
    write_json_atomic(&target, &next)?;
    Ok(json!({ "store": next }))
}

fn project_icon_candidate(raw: &Value) -> Option<Value> {
    let obj = raw.as_object()?;
    let out = pick_fields(
        obj,
        &[
            "id",
            "power",
            "title",
            "svgPathD",
            "totalScore100",
            "rankWithinPower",
            "balancedSvgPathD",
        ],
    );
    out.get("id")?;
    Some(Value::Object(out))
}

type IconIndex = (Value, String, HashMap<String, Vec<Value>>, Vec<Value>);

fn build_icon_index(cfg: &LabdConfig) -> Option<IconIndex> {
    let (perm, _, mtime) = load_audience_file(cfg, "icon-permutation-study.json")?;
    let mut by_power: HashMap<String, Vec<Value>> = HashMap::new();
    let mut by_id: HashMap<String, Value> = HashMap::new();

    if let Some(cands) = perm.get("candidates").and_then(Value::as_array) {
        for raw in cands {
            if let Some(proj) = project_icon_candidate(raw) {
                if let Some(id) = proj.get("id").and_then(Value::as_str) {
                    by_id.insert(id.to_owned(), proj.clone());
                }
                if let Some(p) = proj.get("power").and_then(Value::as_str) {
                    by_power.entry(p.to_owned()).or_default().push(proj);
                }
            }
        }
    }

    let mut ref_ids = HashSet::new();
    if let Some(sel) = perm.get("mikeWorkingSelection").and_then(Value::as_object) {
        for v in sel.values().filter_map(Value::as_str) {
            ref_ids.insert(v.to_owned());
        }
    }
    if let Some(sets) = perm.get("rankedSets").and_then(Value::as_array) {
        for s in sets {
            if let Some(ibp) = s.get("iconsByPower").and_then(Value::as_object) {
                for v in ibp.values().filter_map(Value::as_str) {
                    ref_ids.insert(v.to_owned());
                }
            }
        }
    }
    let set_referenced: Vec<Value> = ref_ids
        .into_iter()
        .filter_map(|id| by_id.get(&id).cloned())
        .collect();
    Some((perm, mtime, by_power, set_referenced))
}

/// `GET /api/icons/studio`
#[must_use]
pub fn load_icon_studio_data(cfg: &LabdConfig, initial_power: Option<&str>) -> Value {
    let icon_audit = load_audience_file(cfg, "icon-system-audit.json").map(|(v, _, _)| v);
    let legibility = load_audience_file(cfg, "visual-legibility-audit.json").map(|(v, _, _)| v);
    let icon_studies = json!({
        "iconAudit": icon_audit,
        "legibilityAudit": legibility,
    });

    let Some((perm, mtime, by_power, set_ref)) = build_icon_index(cfg) else {
        return json!({
            "permutations": null,
            "permutationsMtime": null,
            "iconStudies": icon_studies,
        });
    };

    let active_power = initial_power
        .filter(|p| by_power.contains_key(*p))
        .or_else(|| by_power.contains_key("lust").then_some("lust"))
        .or_else(|| by_power.keys().next().map(String::as_str))
        .unwrap_or("lust")
        .to_owned();

    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for c in set_ref
        .into_iter()
        .chain(by_power.get(&active_power).cloned().unwrap_or_default())
    {
        if let Some(id) = c.get("id").and_then(Value::as_str)
            && seen.insert(id.to_owned())
        {
            candidates.push(c);
        }
    }

    json!({
        "permutations": {
            "generatedAt": perm.get("generatedAt").cloned(),
            "totalCandidates": perm.get("totalCandidates").cloned(),
            "candidatesPerPower": perm.get("candidatesPerPower").cloned(),
            "mikeWorkingSelection": perm.get("mikeWorkingSelection").cloned(),
            "rankedSets": perm.get("rankedSets").cloned(),
            "loadedPowers": [active_power],
            "candidates": candidates,
        },
        "permutationsMtime": mtime,
        "iconStudies": icon_studies,
    })
}

/// `GET /api/icons/candidates/:power`
#[must_use]
pub fn load_icon_candidates_for_power(cfg: &LabdConfig, power: &str) -> Value {
    let candidates = build_icon_index(cfg)
        .and_then(|(_, _, mut by_power, _)| by_power.remove(power))
        .unwrap_or_default();
    json!({
        "power": power,
        "candidates": candidates,
    })
}

/// Overview audience summary matching `loadOverviewAudienceSummary`.
#[must_use]
pub fn load_overview_audience_summary(cfg: &LabdConfig) -> Value {
    let audit = load_audience_file(cfg, "all-120-roles-deck-audit.json").map(|(v, _, _)| v);
    let wb = load_audience_file(cfg, "working-baseline-v1-audit.json").map(|(v, _, _)| v);
    let backup = load_audience_file(cfg, "user-role-selections-live.json").map(|(v, _, _)| v);
    let icon_idx = build_icon_index(cfg);

    let ranked = audit
        .as_ref()
        .and_then(|a| a.get("ranked120"))
        .and_then(Value::as_array);
    let scores: Vec<f64> = ranked
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("deckComposite100").and_then(Value::as_f64))
        .collect();
    let mean_score = (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / (scores.len() as f64));

    let edited_cnt = backup
        .as_ref()
        .and_then(|b| b.get("chosenOption"))
        .and_then(Value::as_object)
        .map_or(0, |m| {
            m.values()
                .filter(|v| v.as_f64().is_some_and(|n| n > 0.0))
                .count()
        });
    let queued_cnt = backup
        .as_ref()
        .and_then(|b| b.get("queuedMap"))
        .and_then(Value::as_object)
        .map_or(0, |m| {
            m.values().filter(|v| v.as_bool() == Some(true)).count()
        });
    let custom_cnt = backup
        .as_ref()
        .and_then(|b| b.get("customPrint"))
        .and_then(Value::as_object)
        .map_or(0, Map::len);

    json!({
        "roles": {
            "totalCards": ranked.map_or(120, Vec::len),
            "meanScore": mean_score,
            "tierCounts": audit.as_ref().and_then(|a| a.get("tierCounts")).cloned(),
            "workingBaselineObjective": wb
                .as_ref()
                .and_then(|w| w.get("summary"))
                .and_then(|s| s.get("totalDeckObjective100"))
                .cloned(),
            "backupEditedCount": edited_cnt,
            "backupCustomCount": custom_cnt,
            "backupQueuedCount": queued_cnt,
            "backupSavedAt": backup.as_ref().and_then(|b| b.get("savedAt")).cloned(),
        },
        "icons": icon_idx.map(|(perm, _, _, set_ref)| {
            json!({
                "totalCandidates": perm.get("totalCandidates").cloned(),
                "mikeWorkingSelection": perm.get("mikeWorkingSelection").cloned(),
                "rankedSets": perm.get("rankedSets").cloned(),
                "setReferenced": set_ref,
            })
        }),
    })
}
