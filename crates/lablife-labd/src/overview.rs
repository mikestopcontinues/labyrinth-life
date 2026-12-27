//! Overview aggregator, discovery loops, ablations, sweep config editor, and priority queue
//! endpoints matching `apps/lllab` contracts verbatim.

use crate::audience_api::{load_human_role_rater_bundle, load_overview_audience_summary};
use crate::config::{
    LabdConfig, format_bytes, read_json_with_stat, safe_resolve, write_json_atomic,
};
use crate::error::{LabdError, LabdResult};
use crate::manifest::load_manifest;
use crate::rules::load_rules_payload;
use jiff::Timestamp;
use lablife_audience::BggCqrModelV3;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub const PRIORITY_REQUESTS_FILENAME: &str = "priority-requests.json";
const MAX_PENDING_PRIORITY: usize = 24;

fn default_sweep_config() -> Value {
    json!({
        "schemaVersion": 1,
        "updatedAt": "2026-12-27T00:00:00Z",
        "updatedBy": "default",
        "axes": {
            "board": ["open", "pm9"],
            "turn_order": ["choice"],
            "hazards": ["physical-only"],
            "void_rule": ["optional-swap"],
            "hazard_move": ["stop", "ricochet"],
            "luck": ["draw2-keep3", "draw3-keep3"],
            "sanctuary_slot": ["know-how", "luck"],
            "sanctuary_mode": ["self-or-perim", "self-and-perim"],
            "command": ["hijack3", "canon3"],
            "know_how_override": ["remove-only"],
            "deck_exhaustion": ["reshuffle"],
            "move_steps": ["5"],
            "power_use": ["optional"],
            "fresh_hex": ["once-per-turn", "off"],
            "goal_swap": ["draw2-pick1", "blind-top"],
            "market_mode": ["blind-deck", "open-2", "open-3"],
            "chapters_mode": ["off", "midlife-50", "three-act-33-66"],
            "side_hustle_mode": ["off", "luck-only", "know-how-only", "greed-only"],
            "greed_reinvention": ["off", "on"],
            "last_lap_finale": ["off", "on"],
            "mid_stride_play": ["off", "on"],
            "creativity_mode": ["board-only"],
            "faith_mode": ["own-goal-only"],
            "two_player_mode": ["standard", "twin-explorers-sum"],
        },
        "targetRange": {
            "min": 10,
            "max": 30,
            "coarseStep": 3,
        },
        "constraints": {
            "requireCoherent": true,
        },
        "sampler": {
            "batchGames": 1900,
            "maxCellN": 120,
            "frontierAlpha": 0.55,
            "openWeight": 0.80,
        },
    })
}

/// `GET /api/sweep`
#[must_use]
pub fn load_sweep_data(cfg: &LabdConfig) -> Value {
    let cfg_hit = safe_resolve(&cfg.data_dir, "sweep-config.json")
        .and_then(|p| read_json_with_stat(&p));
    let status_hit = safe_resolve(&cfg.data_dir, "sweep-status.json")
        .and_then(|p| read_json_with_stat(&p));
    let (config, config_exists, config_mtime) = match cfg_hit {
        Some((v, _, iso)) => (v, true, Some(iso)),
        None => (default_sweep_config(), false, None),
    };
    let (status, status_mtime) = match status_hit {
        Some((v, _, iso)) => (Some(v), Some(iso)),
        None => (None, None),
    };
    json!({
        "config": config,
        "configExists": config_exists,
        "configMtimeIso": config_mtime,
        "status": status,
        "statusMtimeIso": status_mtime,
        "dataDir": cfg.data_dir.display().to_string(),
    })
}

/// `POST /api/sweep`
pub fn save_sweep_config(cfg: &LabdConfig, mut input: Value) -> LabdResult<Value> {
    let Some(obj) = input.as_object_mut() else {
        return Err(LabdError::BadRequest("sweep config must be a JSON object".to_owned()));
    };
    obj.remove("targetLadders");
    if let Some(axes) = obj.get_mut("axes").and_then(Value::as_object_mut) {
        axes.remove("target_ladders");
        for (k, def) in [
            ("move_steps", "5"),
            ("power_use", "mandatory"),
            ("fresh_hex", "off"),
            ("goal_swap", "blind-top"),
            ("market_mode", "blind-deck"),
            ("chapters_mode", "off"),
            ("side_hustle_mode", "off"),
            ("greed_reinvention", "off"),
            ("last_lap_finale", "off"),
            ("mid_stride_play", "off"),
            ("creativity_mode", "board-only"),
            ("faith_mode", "own-goal-only"),
            ("two_player_mode", "standard"),
        ] {
            let empty = axes
                .get(k)
                .and_then(Value::as_array)
                .is_none_or(Vec::is_empty);
            if empty {
                axes.insert(k.to_owned(), json!([def]));
            }
        }
    }
    obj.insert("schemaVersion".to_owned(), json!(1));
    obj.insert("updatedAt".to_owned(), json!(Timestamp::now().to_string()));
    obj.insert("updatedBy".to_owned(), json!("lllab-sweep-ui"));

    let parsed_cfg: lablife_lab::surrogate::SweepConfig = serde_json::from_value(input.clone())
        .map_err(|e| LabdError::BadRequest(format!("invalid sweep config schema: {e}")))?;
    let space = lablife_lab::surrogate::CartesianSpace::from_sweep_config(parsed_cfg)
        .map_err(LabdError::BadRequest)?;
    let total_configs = space.total_configs;

    let target = safe_resolve(&cfg.data_dir, "sweep-config.json")
        .ok_or_else(|| LabdError::BadRequest("invalid sweep-config.json path".to_owned()))?;
    write_json_atomic(&target, &input)?;
    Ok(json!({
        "ok": true,
        "config": input,
        "totalConfigs": total_configs,
    }))
}

fn canonicalize_priority_axes(axes: &Value) -> Value {
    let mut m = axes.as_object().cloned().unwrap_or_default();
    let get_s = |map: &Map<String, Value>, k: &str, def: &str| -> String {
        map.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(def)
            .to_owned()
    };
    let slot = get_s(&m, "sanctuary_slot", "none");
    if slot == "none" {
        m.insert("sanctuary_mode".to_owned(), json!("none"));
    } else if slot == "luck" {
        m.insert("luck".to_owned(), json!("sanctuary"));
    }
    if m.get("know_how_override").is_none() {
        m.insert("know_how_override".to_owned(), json!(""));
    }
    if m.get("deck_exhaustion").is_none() {
        m.insert("deck_exhaustion".to_owned(), json!(""));
    }
    for (k, def) in [
        ("move_steps", "5"),
        ("power_use", "mandatory"),
        ("fresh_hex", "off"),
        ("goal_swap", "blind-top"),
        ("market_mode", "blind-deck"),
        ("chapters_mode", "off"),
        ("side_hustle_mode", "off"),
        ("greed_reinvention", "off"),
        ("last_lap_finale", "off"),
        ("mid_stride_play", "off"),
        ("creativity_mode", "board-only"),
        ("faith_mode", "own-goal-only"),
        ("two_player_mode", "standard"),
    ] {
        let v = get_s(&m, k, def);
        m.insert(k.to_owned(), json!(v));
    }
    Value::Object(m)
}

fn semantic_priority_cell_key(axes: &Value, players: i64, target: i64) -> String {
    let g = |k: &str| axes.get(k).and_then(Value::as_str).unwrap_or("");
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|p{players}|t{target}",
        g("board"),
        g("turn_order"),
        g("hazards"),
        g("void_rule"),
        g("hazard_move"),
        g("luck"),
        g("sanctuary_slot"),
        g("sanctuary_mode"),
        g("command"),
        g("know_how_override"),
        g("deck_exhaustion"),
        g("move_steps"),
        g("power_use"),
        g("fresh_hex"),
        g("goal_swap"),
        g("market_mode"),
        g("chapters_mode"),
        g("side_hustle_mode"),
        g("greed_reinvention"),
        g("last_lap_finale"),
        g("mid_stride_play"),
        g("creativity_mode"),
        g("faith_mode"),
        g("two_player_mode"),
    )
}

/// `GET /api/priority`
#[must_use]
pub fn load_priority_requests(cfg: &LabdConfig) -> Vec<Value> {
    let Some(path) = safe_resolve(&cfg.data_dir, PRIORITY_REQUESTS_FILENAME) else {
        return Vec::new();
    };
    read_json_with_stat(&path)
        .and_then(|(v, _, _)| v.get("requests").and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

/// `POST /api/priority/batch`
pub fn enqueue_priority_batch(cfg: &LabdConfig, inputs: &[Value]) -> LabdResult<Value> {
    if inputs.is_empty() || inputs.len() > MAX_PENDING_PRIORITY {
        return Err(LabdError::BadRequest(format!(
            "priority batch must contain 1..={MAX_PENDING_PRIORITY} entries"
        )));
    }
    let mut existing = load_priority_requests(cfg);
    let now_ms = Timestamp::now().as_millisecond();
    let now_iso = Timestamp::now().to_string();

    let mut touched = Vec::with_capacity(inputs.len());
    let mut added_count = 0usize;
    let mut dedup_count = 0usize;

    for (i, item) in inputs.iter().enumerate() {
        let Some(axes_raw) = item.get("axes") else {
            return Err(LabdError::BadRequest("priority item missing `axes`".to_owned()));
        };
        let players = item
            .get("players")
            .and_then(Value::as_i64)
            .filter(|p| (2..=6).contains(p))
            .ok_or_else(|| LabdError::BadRequest("players must be in 2..=6".to_owned()))?;
        let target = item
            .get("target")
            .and_then(Value::as_i64)
            .filter(|t| (3..=50).contains(t))
            .ok_or_else(|| LabdError::BadRequest("target must be in 3..=50".to_owned()))?;
        let min_games = item
            .get("minGames")
            .and_then(Value::as_i64)
            .unwrap_or(16)
            .clamp(4, 360);

        let axes = canonicalize_priority_axes(axes_raw);
        let cell_key = semantic_priority_cell_key(&axes, players, target);

        if let Some(pos) = existing.iter().position(|r| {
            let ra = r.get("axes").unwrap_or(&Value::Null);
            let rp = r.get("players").and_then(Value::as_i64).unwrap_or(0);
            let rt = r.get("target").and_then(Value::as_i64).unwrap_or(0);
            semantic_priority_cell_key(ra, rp, rt) == cell_key
        }) {
            let prev_mg = existing[pos]
                .get("minGames")
                .and_then(Value::as_i64)
                .unwrap_or(16);
            if let Some(m) = existing[pos].as_object_mut() {
                m.insert("axes".to_owned(), axes);
                m.insert("minGames".to_owned(), json!(prev_mg.max(min_games)));
                m.insert("requestedAt".to_owned(), json!(now_iso.clone()));
            }
            touched.push(existing[pos].clone());
            dedup_count += 1;
        } else {
            let created = json!({
                "id": format!("req-{now_ms}-{i}-{players}p-{target}"),
                "axes": axes,
                "players": players,
                "target": target,
                "minGames": min_games,
                "requestedAt": now_iso,
            });
            existing.push(created.clone());
            touched.push(created);
            added_count += 1;
        }
    }

    if existing.len() > MAX_PENDING_PRIORITY {
        let drop_n = existing.len() - MAX_PENDING_PRIORITY;
        existing.drain(0..drop_n);
    }

    let target_path = safe_resolve(&cfg.data_dir, PRIORITY_REQUESTS_FILENAME)
        .ok_or_else(|| LabdError::BadRequest("invalid priority-requests.json path".to_owned()))?;
    write_json_atomic(&target_path, &json!({ "version": 1, "requests": existing }))?;

    Ok(json!({
        "requests": touched,
        "addedCount": added_count,
        "deduplicatedCount": dedup_count,
        "pendingCount": existing.len(),
    }))
}

/// `GET /api/loops`
#[must_use]
pub fn load_loops_data(cfg: &LabdConfig, has_cqr_model: bool) -> Value {
    let loops_hit =
        safe_resolve(&cfg.data_dir, "loops.json").and_then(|p| read_json_with_stat(&p));
    let manifest = load_manifest(cfg, has_cqr_model);
    let datasets: Vec<Value> = manifest
        .get("datasets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|mut d| {
            let sz_label = d
                .get("size")
                .and_then(Value::as_u64)
                .map_or_else(|| "—".to_owned(), format_bytes);
            if let Some(m) = d.as_object_mut() {
                m.insert("sizeLabel".to_owned(), json!(sz_label));
            }
            d
        })
        .collect();
    json!({
        "loops": loops_hit.as_ref().map(|(v, _, _)| v),
        "loopsMtime": loops_hit.as_ref().map(|(_, _, iso)| iso),
        "datasets": datasets,
        "dataDir": cfg.data_dir.display().to_string(),
    })
}

/// `GET /api/ablations`
#[must_use]
pub fn load_ablations_data(cfg: &LabdConfig) -> Value {
    let Some(ab_dir) = safe_resolve(&cfg.data_dir, "ablations") else {
        return json!({ "ready": false, "updatedAt": null, "index": [], "experiments": [] });
    };
    let Some(idx_path) = safe_resolve(&ab_dir, "index.json") else {
        return json!({ "ready": false, "updatedAt": null, "index": [], "experiments": [] });
    };
    let Some((index_doc, _, _)) = read_json_with_stat(&idx_path) else {
        return json!({ "ready": false, "updatedAt": null, "index": [], "experiments": [] });
    };
    let index_entries = index_doc
        .get("experiments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut experiments = Vec::new();
    for entry in &index_entries {
        if let Some(file) = entry.get("file").and_then(Value::as_str)
            && let Some(exp_path) = safe_resolve(&ab_dir, file)
            && let Some((exp, _, _)) = read_json_with_stat(&exp_path)
        {
            experiments.push(exp);
        }
    }
    json!({
        "ready": !experiments.is_empty(),
        "updatedAt": index_doc.get("updatedAt").cloned(),
        "index": index_entries,
        "experiments": experiments,
    })
}

/// `GET /api/overview`
pub async fn load_overview_data(
    cfg: &LabdConfig,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let prio_count = load_priority_requests(cfg).len();
    let rules = load_rules_payload(cfg, cqr_model).await?;
    let sweep = load_sweep_data(cfg);
    let audience = load_overview_audience_summary(cfg);
    let rater_bundle = load_human_role_rater_bundle(cfg);
    let manifest = load_manifest(cfg, cqr_model.is_some());

    let candidates: Vec<Value> = rules
        .get("records")
        .and_then(Value::as_array)
        .map_or_default(|arr| arr.iter().take(240).cloned().collect());

    let pages = manifest
        .get("pages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rules_count = pages
        .iter()
        .filter(|p| p.get("section").and_then(Value::as_str) == Some("rules"))
        .count();
    let audience_count = pages
        .iter()
        .filter(|p| p.get("section").and_then(Value::as_str) == Some("audience"))
        .count();

    let ratings = rater_bundle
        .get("store")
        .and_then(|s| s.get("ratings"))
        .and_then(Value::as_array);
    let raters_set: HashSet<&str> = ratings
        .into_iter()
        .flatten()
        .filter_map(|r| r.get("raterSlug").and_then(Value::as_str))
        .collect();
    let pool_size = rater_bundle
        .get("pool")
        .and_then(|p| p.get("roles"))
        .and_then(Value::as_array)
        .map_or(0, Vec::len);

    Ok(json!({
        "ruleset": {
            "ready": rules.get("ready").and_then(Value::as_bool).unwrap_or(false),
            "epoch": rules.get("epoch").cloned().unwrap_or_else(|| json!("mp")),
            "model": rules.get("model").cloned(),
            "generatedAt": rules.get("generatedAt").cloned(),
            "bayesianRun": rules.get("bayesianRun").cloned(),
            "defaultKey": rules.get("topPeakKey").cloned(),
            "candidates": candidates,
            "initialDetails": rules.get("initialDetails").cloned().unwrap_or_else(|| json!({})),
        },
        "sweep": {
            "config": sweep.get("config").cloned(),
            "status": sweep.get("status").cloned(),
            "pendingPriorityCount": prio_count,
        },
        "audience": audience,
        "rater": {
            "poolSize": pool_size,
            "totalRatings": ratings.map_or(0, Vec::len),
            "ratersCount": raters_set.len(),
            "updatedAt": rater_bundle.get("store").and_then(|s| s.get("updatedAt")).cloned(),
        },
        "reports": {
            "rulesCount": rules_count,
            "audienceCount": audience_count,
        },
    }))
}
