//! Sweep config editor (`GET`/`POST /api/sweep`) and priority queue (`GET`/`POST /api/priority*`)
//! endpoints with stat-cached `spawn_blocking` reads and atomic corrupt-backup writes.

use crate::cache::{LabdCache, read_json_value_blocking};
use crate::config::{LabdConfig, read_json_with_stat, safe_resolve, write_json_atomic};
use crate::error::{LabdError, LabdResult};
use crate::rules::load_mp_option_performance_cached;
use jiff::Timestamp;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const PRIORITY_REQUESTS_FILENAME: &str = "priority-requests.json";
const MAX_PENDING_PRIORITY: usize = 24;

fn default_sweep_config() -> Value {
    json!({
        "schemaVersion": 1,
        "updatedAt": "2026-12-31T00:00:00Z",
        "updatedBy": "default",
        "axes": {
            "board": ["open", "pm18"],
            "hazard_move": ["stop", "ricochet"],
            "fresh_hex": ["off", "once-per-turn"],
            "goal_swap": ["blind-top", "draw2-pick1", "draw1-pick-hand"],
            "sanctuary_slot": ["none", "know-how", "luck", "philosophy"],
            "sanctuary_mode": ["self-or-perim", "self-and-perim", "card-only", "self-or-card", "self-and-card"],
            "luck": ["draw3-keep3", "draw2-keep3", "replace-hand"],
            "philosophy_mode": ["discard-blind-top", "discard-draw2-pick1", "discard-draw1-hand", "keep-goal-hand"],
            "command": ["canon5", "canon3", "hijack3"],
            "stealth_mode": ["white-only", "white-or-same-card", "same-card-only", "local-teleport"],
            "charm_mode": ["flip-only", "peek-and-swap", "flip-and-peek"],
            "chapters_mode": ["off", "midlife-50", "late-twist-66", "three-act-33-66"],
            "side_hustle_mode": ["off", "luck-only", "know-how-only", "greed-only"],
            "greed_reinvention": ["off", "on"],
        },
        "targetRange": {
            "min": 10,
            "max": 34,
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

/// `GET /api/sweep` (stat-cached & `spawn_blocking`-parsed via `LabdCache`).
pub async fn load_sweep_data_cached(cfg: &LabdConfig, cache: &LabdCache) -> Value {
    let cfg_path = cfg.sweep_config_path();
    let status_path = safe_resolve(&cfg.data_dir, "sweep-status.json");
    let (cfg_hit, status_hit, opt_perf_res) = tokio::join!(
        cache
            .json_files
            .get_or_load_path(&cfg_path, read_json_value_blocking),
        async {
            match status_path.as_deref() {
                Some(p) => {
                    cache
                        .json_files
                        .get_or_load_path(p, read_json_value_blocking)
                        .await
                }
                None => None,
            }
        },
        load_mp_option_performance_cached(cfg, cache),
    );
    let (config, config_exists, config_mtime) = match cfg_hit {
        Some((v, iso)) => ((*v).clone(), true, Some(iso)),
        None => (default_sweep_config(), false, None),
    };
    let (status, status_mtime) = match status_hit {
        Some((v, iso)) => (Some((*v).clone()), Some(iso)),
        None => (None, None),
    };
    let option_performance = match opt_perf_res {
        Ok(map) => serde_json::to_value(map.as_ref()).unwrap_or_else(|_| json!({})),
        Err(err) => {
            tracing::warn!(error = %err, "MP option performance unavailable on /api/sweep");
            json!({})
        }
    };
    json!({
        "config": config,
        "configExists": config_exists,
        "configMtimeIso": config_mtime,
        "status": status,
        "statusMtimeIso": status_mtime,
        "dataDir": cfg.data_dir.display().to_string(),
        "optionPerformance": option_performance,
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
    let empty_perf: BTreeMap<String, Value> = BTreeMap::new();
    json!({
        "config": config,
        "configExists": config_exists,
        "configMtimeIso": config_mtime,
        "status": status,
        "statusMtimeIso": status_mtime,
        "dataDir": cfg.data_dir.display().to_string(),
        "optionPerformance": empty_perf,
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
        let optional_defaults = lablife_core::AxisId::ALL
            .into_iter()
            .filter(|axis| axis.optional_in_sweep())
            .map(|axis| (axis.sweep_key(), axis.rules_default()));
        for (k, def) in optional_defaults {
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

fn attach_priority_cell_key(item: &mut Value) {
    let Some(obj) = item.as_object_mut() else {
        return;
    };
    let Some(axes) = obj.get("axes") else { return };
    let Some(players) = obj.get("players").and_then(Value::as_i64) else {
        return;
    };
    let Some(target) = obj.get("target").and_then(Value::as_i64) else {
        return;
    };
    if let Some(cell_key) = semantic_priority_cell_key_from_value(axes, players, target) {
        obj.insert("cellKey".to_owned(), Value::String(cell_key));
    }
}

/// `GET /api/priority` (stat-cached & `spawn_blocking`-parsed via `LabdCache`).
pub async fn load_priority_requests_cached(cfg: &LabdConfig, cache: &LabdCache) -> Vec<Value> {
    let path = cfg.priority_requests_path();
    let Some((doc, _)) = cache
        .json_files
        .get_or_load_path(&path, read_json_value_blocking)
        .await
    else {
        return Vec::new();
    };
    let mut reqs = doc
        .get("requests")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for r in &mut reqs {
        attach_priority_cell_key(r);
    }
    reqs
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
        Ok(mut reqs) => {
            for r in &mut reqs {
                attach_priority_cell_key(r);
            }
            reqs
        }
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
                m.insert("cellKey".to_owned(), json!(cell_key));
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
                "cellKey": cell_key,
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
