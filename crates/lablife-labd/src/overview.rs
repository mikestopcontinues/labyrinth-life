//! Overview aggregator, discovery loops, ablations, sweep config editor, and priority queue
//! endpoints matching `apps/lllab` contracts verbatim.

use crate::audience_api::{
    load_overview_audience_summary_cached, load_rater_overview_stats_cached,
};
use crate::cache::LabdCache;
use crate::config::{
    LabdConfig, format_bytes, read_json_with_stat, safe_resolve, write_json_atomic,
};
use crate::error::{LabdError, LabdResult};
use crate::manifest::{load_manifest, load_manifest_cached};
use crate::rules::load_rules_snapshot_cached;
use axum::body::Bytes;
use jiff::Timestamp;
use lablife_audience::BggCqrModelV3;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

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
    let cfg_hit = read_json_with_stat(&cfg.sweep_config_path());
    let status_hit =
        safe_resolve(&cfg.data_dir, "sweep-status.json").and_then(|p| read_json_with_stat(&p));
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
        return Err(LabdError::BadRequest(
            "sweep config must be a JSON object".to_owned(),
        ));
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

    let parsed_cfg: lablife_lab::surrogate::SweepConfig = serde_json::from_value(input)
        .map_err(|e| LabdError::BadRequest(format!("invalid sweep config schema: {e}")))?;
    let space = lablife_lab::surrogate::CartesianSpace::from_sweep_config(parsed_cfg.clone())
        .map_err(LabdError::BadRequest)?;
    let total_configs = space.total_configs;

    let target = cfg.sweep_config_path();
    write_json_atomic(&target, &parsed_cfg)?;
    let canonical = serde_json::to_value(&parsed_cfg)?;
    Ok(json!({
        "ok": true,
        "config": canonical,
        "totalConfigs": total_configs,
    }))
}

fn canonicalize_and_validate_priority_axes(
    axes_raw: &Value,
) -> LabdResult<(lablife_audience::RulesetAxes, Value)> {
    let raw_axes: lablife_audience::RulesetAxes = serde_json::from_value(axes_raw.clone())
        .map_err(|e| LabdError::BadRequest(format!("invalid priority axes schema: {e}")))?;

    // Validate raw non-empty values strictly BEFORE normalizing omitted defaults so unknown
    // Wave-A/B strings or incoherent combinations (e.g. blind-deck + board-or-market) fail 400.
    lablife_audience::try_build_ruleset_from_axes(&raw_axes)
        .map_err(|e| LabdError::BadRequest(format!("incoherent priority axes: {e}")))?;

    let axes =
        lablife_lab::surrogate::NormalizedAxes::from_axes(&raw_axes).to_canonical_ruleset_axes();
    let val = serde_json::to_value(&axes)?;
    Ok((axes, val))
}

fn semantic_priority_cell_key_from_value(
    axes: &Value,
    players: i64,
    target: i64,
) -> Option<String> {
    let parsed: lablife_audience::RulesetAxes = serde_json::from_value(axes.clone()).ok()?;
    Some(lablife_lab::surrogate::semantic_cell_key(
        &parsed,
        players as usize,
        target as i16,
    ))
}

fn parse_priority_requests_bytes(raw: &[u8]) -> Result<Vec<Value>, String> {
    let val: Value = serde_json::from_slice(raw).map_err(|e| format!("invalid JSON: {e}"))?;
    val.get("requests")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| "missing or non-array `requests` field".to_owned())
}

fn write_unique_corrupt_backup(path: &Path, raw: &[u8]) -> LabdResult<PathBuf> {
    use std::io::Write;
    let now_ms = Timestamp::now().as_millisecond();
    let mut suffix = 0u64;
    loop {
        let candidate = if suffix == 0 {
            PathBuf::from(format!("{}.corrupt.{now_ms}.bak", path.display()))
        } else {
            PathBuf::from(format!("{}.corrupt.{now_ms}.{suffix}.bak", path.display()))
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                file.write_all(raw).map_err(|source| LabdError::Io {
                    path: candidate.display().to_string(),
                    source,
                })?;
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && suffix < 10_000 => {
                suffix += 1;
            }
            Err(source) => {
                return Err(LabdError::Io {
                    path: candidate.display().to_string(),
                    source,
                });
            }
        }
    }
}

fn load_priority_requests_for_write(path: &Path) -> LabdResult<Vec<Value>> {
    let raw = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(LabdError::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };
    match parse_priority_requests_bytes(&raw) {
        Ok(reqs) => Ok(reqs),
        Err(detail) => {
            let backup_path = write_unique_corrupt_backup(path, &raw)?;
            tracing::warn!(
                path = %path.display(),
                backup = %backup_path.display(),
                detail = %detail,
                "existing priority-requests.json is corrupt; preserved backup before resetting queue"
            );
            Ok(Vec::new())
        }
    }
}

/// `GET /api/priority`
#[must_use]
pub fn load_priority_requests(cfg: &LabdConfig) -> Vec<Value> {
    let path = cfg.priority_requests_path();
    let raw = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(source) => {
            tracing::warn!(
                path = %path.display(),
                error = %source,
                "priority-requests.json unreadable; returning empty queue on read"
            );
            return Vec::new();
        }
    };
    match parse_priority_requests_bytes(&raw) {
        Ok(reqs) => reqs,
        Err(detail) => {
            tracing::warn!(
                path = %path.display(),
                detail = %detail,
                "priority-requests.json is corrupt; returning empty queue on read"
            );
            Vec::new()
        }
    }
}

/// `POST /api/priority/batch`
pub fn enqueue_priority_batch(cfg: &LabdConfig, inputs: &[Value]) -> LabdResult<Value> {
    if inputs.is_empty() || inputs.len() > MAX_PENDING_PRIORITY {
        return Err(LabdError::BadRequest(format!(
            "priority batch must contain 1..={MAX_PENDING_PRIORITY} entries"
        )));
    }
    let target_path = cfg.priority_requests_path();
    let mut existing = load_priority_requests_for_write(&target_path)?;
    let now_ms = Timestamp::now().as_millisecond();
    let now_iso = Timestamp::now().to_string();

    let mut touched = Vec::with_capacity(inputs.len());
    let mut added_count = 0usize;
    let mut dedup_count = 0usize;

    for (i, item) in inputs.iter().enumerate() {
        let Some(axes_raw) = item.get("axes") else {
            return Err(LabdError::BadRequest(
                "priority item missing `axes`".to_owned(),
            ));
        };
        let players = item
            .get("players")
            .and_then(Value::as_i64)
            .filter(|p| (2..=5).contains(p))
            .ok_or_else(|| LabdError::BadRequest("players must be in 2..=5".to_owned()))?;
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

        let (parsed_axes, axes) = canonicalize_and_validate_priority_axes(axes_raw)?;
        let cell_key = lablife_lab::surrogate::semantic_cell_key(
            &parsed_axes,
            players as usize,
            target as i16,
        );

        if let Some(pos) = existing.iter().position(|r| {
            let ra = r.get("axes").unwrap_or(&Value::Null);
            let rp = r.get("players").and_then(Value::as_i64).unwrap_or(0);
            let rt = r.get("target").and_then(Value::as_i64).unwrap_or(0);
            semantic_priority_cell_key_from_value(ra, rp, rt).as_deref() == Some(cell_key.as_str())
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

    write_json_atomic(&target_path, &json!({ "version": 1, "requests": existing }))?;

    Ok(json!({
        "requests": touched,
        "addedCount": added_count,
        "deduplicatedCount": dedup_count,
        "pendingCount": existing.len(),
    }))
}

fn assemble_loops_data(cfg: &LabdConfig, manifest: &Value) -> Value {
    let loops_hit = safe_resolve(&cfg.data_dir, "loops.json").and_then(|p| read_json_with_stat(&p));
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

/// `GET /api/loops` backed by `LabdCache`.
pub async fn load_loops_data_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    has_cqr_model: bool,
) -> Value {
    let manifest = load_manifest_cached(cfg, cache, has_cqr_model).await;
    assemble_loops_data(cfg, &manifest)
}

/// `GET /api/loops`
#[must_use]
pub fn load_loops_data(cfg: &LabdConfig, has_cqr_model: bool) -> Value {
    let manifest = load_manifest(cfg, has_cqr_model);
    assemble_loops_data(cfg, &manifest)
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

#[derive(Serialize)]
struct OverviewWire<'a> {
    ruleset: &'a Value,
    sweep: Value,
    audience: Value,
    rater: Value,
    reports: Value,
}

/// `GET /api/overview` returning zero-clone serialized JSON `Bytes` backed by `LabdCache`.
pub async fn load_overview_bytes_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Bytes> {
    let prio_count = load_priority_requests(cfg).len();
    let rules_snap = load_rules_snapshot_cached(cfg, cache, cqr_model).await?;
    let sweep = load_sweep_data(cfg);
    let audience = load_overview_audience_summary_cached(cfg, cache).await;
    let rater = load_rater_overview_stats_cached(cfg, cache).await;
    let manifest = load_manifest_cached(cfg, cache, cqr_model.is_some()).await;

    let pages = manifest
        .get("pages")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let rules_count = pages
        .iter()
        .filter(|p| p.get("section").and_then(Value::as_str) == Some("rules"))
        .count();
    let audience_count = pages
        .iter()
        .filter(|p| p.get("section").and_then(Value::as_str) == Some("audience"))
        .count();

    let wire = OverviewWire {
        ruleset: &rules_snap.overview_ruleset,
        sweep: json!({
            "config": sweep.get("config"),
            "status": sweep.get("status"),
            "pendingPriorityCount": prio_count,
        }),
        audience,
        rater,
        reports: json!({
            "rulesCount": rules_count,
            "audienceCount": audience_count,
        }),
    };
    Ok(Bytes::from(serde_json::to_vec(&wire)?))
}

/// `GET /api/overview` backed by cached `RulesSnapshot`, `IconIndex`, and `StatFileCache`.
pub async fn load_overview_data_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    let bytes = load_overview_bytes_cached(cfg, cache, cqr_model).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

/// `GET /api/overview`
pub async fn load_overview_data(
    cfg: &LabdConfig,
    cqr_model: Option<&BggCqrModelV3>,
) -> LabdResult<Value> {
    load_overview_data_cached(cfg, &LabdCache::new(), cqr_model).await
}
