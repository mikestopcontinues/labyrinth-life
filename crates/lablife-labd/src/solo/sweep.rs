//! Continuous Solo Wave-6 sweep configuration (`GET`/`POST /api/solo/sweep-config`),
//! active-mask compilation, optional atomic Cosmo SSH push, and bounded pull sync
//! (`POST /api/solo/sync-cosmo`).

use super::tuner::canonical_wave6_multi_mode_space;
use super::{resolve_bayes_status_path, resolve_solo_dbs_with_stamps};
use crate::cache::{LabdCache, read_json_value_blocking};
use crate::config::{LabdConfig, read_json_with_stat, write_json_atomic};
use crate::error::{LabdError, LabdResult};
use jiff::Timestamp;
use lablife_audience::solo_space::{canonical_solo_wave6_space, solo_wave6_default_sampler_config};
use lablife_lab::surrogate::{
    MultiModeActiveMask, MultiModeFactorSpace, MultiModeSamplerConfig, MultiModeSweepConfig,
};
use serde_json::{Map, Value, json};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

pub const SOLO_SWEEP_CONFIG_FILENAME: &str = "solo-sweep-config.json";
const COSMO_PUSH_TIMEOUT: Duration = Duration::from_secs(15);
const COSMO_SYNC_TIMEOUT: Duration = Duration::from_secs(60);

fn default_sampler() -> MultiModeSamplerConfig {
    let d = solo_wave6_default_sampler_config();
    MultiModeSamplerConfig {
        screen_budget: d.screen_budget,
        promote_budget: d.promote_budget,
        min_per_mode_screen: d.min_per_mode_screen,
        frontier_alpha: d.frontier_alpha,
    }
}

/// Serializes the canonical Wave-6 4-mode schema plus exact coherent cell counts for the UI.
#[must_use]
pub fn serialize_wave6_space_meta() -> Value {
    let def = canonical_solo_wave6_space();
    let space = canonical_wave6_multi_mode_space();
    let mut total_coherent = 0usize;
    let modes: Vec<Value> = def
        .modes
        .iter()
        .map(|m| {
            let count = space
                .mode_index(m.mode_id)
                .map_or(0, |idx| space.enumerate_mode_cells(idx).len());
            total_coherent += count;
            let mut val = serde_json::to_value(m).unwrap_or(Value::Null);
            if let Some(obj) = val.as_object_mut() {
                obj.insert("totalCoherentCells".to_owned(), Value::from(count));
            }
            val
        })
        .collect();
    json!({
        "sharedAxes": def.shared_axes,
        "totalCoherentCells": total_coherent,
        "modes": modes,
    })
}

fn mask_stats(
    space: &MultiModeFactorSpace,
    mask: &MultiModeActiveMask,
) -> (usize, usize, Map<String, Value>) {
    let mut total_coherent = 0usize;
    let mut by_mode = Map::new();
    for mode_idx in 0..space.mode_count() {
        let Some(mode_id) = space.mode_id(mode_idx) else {
            continue;
        };
        total_coherent += space.enumerate_mode_cells(mode_idx).len();
        by_mode.insert(
            mode_id.to_owned(),
            Value::from(mask.active_mode_cell_count(mode_idx)),
        );
    }
    (mask.active_cell_count(), total_coherent, by_mode)
}

fn read_sweep_config_from_disk(
    cfg: &LabdConfig,
    space: &MultiModeFactorSpace,
) -> (MultiModeSweepConfig, bool, Option<String>) {
    let path = cfg.solo_sweep_config_path();
    let default_cfg = space.default_sweep_config(default_sampler());
    let Some((raw_val, _, _)) = read_json_with_stat(&path) else {
        if path.exists() {
            return (
                default_cfg,
                true,
                Some("Existing solo-sweep-config.json is unreadable or invalid JSON.".to_owned()),
            );
        }
        return (default_cfg, false, None);
    };
    let parsed: MultiModeSweepConfig = match serde_json::from_value(raw_val) {
        Ok(c) => c,
        Err(err) => {
            return (
                default_cfg,
                true,
                Some(format!(
                    "Existing solo-sweep-config.json failed schema parse: {err}"
                )),
            );
        }
    };
    if let Err(err) = space.compile_active_mask(&parsed) {
        return (
            default_cfg,
            true,
            Some(format!(
                "Existing solo-sweep-config.json failed validation: {err}"
            )),
        );
    }
    (parsed, true, None)
}

/// Loads the active compiled mask for `/api/solo/tuner` (`None` if absent or invalid).
#[must_use]
pub fn load_active_sweep_mask(
    cfg: &LabdConfig,
    space: &MultiModeFactorSpace,
) -> Option<MultiModeActiveMask> {
    let path = cfg.solo_sweep_config_path();
    let (raw_val, _, _) = read_json_with_stat(&path)?;
    let parsed: MultiModeSweepConfig = serde_json::from_value(raw_val).ok()?;
    space.compile_active_mask(&parsed).ok()
}

/// `GET /api/solo/sweep-config?dataset=<key>`
pub async fn load_solo_sweep_config_response(
    cfg: &LabdConfig,
    cache: &LabdCache,
    requested_dataset: Option<&str>,
) -> LabdResult<Value> {
    let space = canonical_wave6_multi_mode_space();
    let (config, config_exists, config_error) = read_sweep_config_from_disk(cfg, space);
    let mask = space
        .compile_active_mask(&config)
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("default sweep mask invalid: {e}")))?;
    let (active_grid_size, total_coherent_cells, mode_active_cells) = mask_stats(space, &mask);

    let found = resolve_solo_dbs_with_stamps(cfg);
    let ds_key = requested_dataset
        .and_then(|d| found.iter().find(|(k, _, _, _, _)| *k == d))
        .or_else(|| found.first())
        .map(|&(k, _, _, _, _)| k);
    let status = match ds_key.and_then(|k| resolve_bayes_status_path(cfg, &found, k)) {
        Some(p) => cache
            .json_files
            .get_or_load_path(&p, read_json_value_blocking)
            .await
            .map(|(v, _)| (*v).clone()),
        None => None,
    };

    Ok(json!({
        "config": config,
        "configExists": config_exists,
        "configError": config_error,
        "spaceMeta": serialize_wave6_space_meta(),
        "status": status,
        "cosmoHost": cfg.solo_cosmo_host,
        "activeGridSize": active_grid_size,
        "totalCoherentCells": total_coherent_cells,
        "modeActiveCells": mode_active_cells,
    }))
}

async fn push_config_json_to_cosmo(host: &str, json_bytes: &[u8]) -> Result<(), String> {
    let remote_cmd = "set -eu; D=\"${XDG_DATA_HOME:-$HOME/.local/share}/lablife\"; mkdir -p \"$D\"; T=\"$(mktemp \"$D/.solo-sweep-config.json.XXXXXX\")\"; trap 'rm -f \"$T\"' EXIT INT TERM; cat > \"$T\"; mv -f \"$T\" \"$D/solo-sweep-config.json\"; trap - EXIT INT TERM";
    let mut child = Command::new("ssh")
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("ConnectTimeout=5")
        .arg(host)
        .arg("sh")
        .arg("-c")
        .arg(remote_cmd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn ssh to `{host}`: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(json_bytes)
            .await
            .map_err(|e| format!("failed streaming config JSON to `{host}`: {e}"))?;
        drop(stdin);
    }
    let output = tokio::time::timeout(COSMO_PUSH_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| {
            format!(
                "ssh push to `{host}` timed out after {}s",
                COSMO_PUSH_TIMEOUT.as_secs()
            )
        })?
        .map_err(|e| format!("ssh push to `{host}` failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            format!("exit {}", output.status)
        } else {
            stderr
        };
        return Err(format!("Cosmo push failed: {detail}"));
    }
    Ok(())
}

/// `POST /api/solo/sweep-config` validating strictly, writing atomically locally, and pushing
/// atomically to Cosmo when `cfg.solo_cosmo_host` is configured.
pub async fn save_solo_sweep_config(cfg: &LabdConfig, input: Value) -> LabdResult<Value> {
    let space = canonical_wave6_multi_mode_space();
    let mut parsed: MultiModeSweepConfig = serde_json::from_value(input)
        .map_err(|e| LabdError::BadRequest(format!("invalid solo sweep config payload: {e}")))?;
    if parsed.schema_version != 1 {
        return Err(LabdError::BadRequest(format!(
            "unsupported solo sweep config schemaVersion {} (expected 1)",
            parsed.schema_version
        )));
    }
    // Ensure disabled modes keep valid saved maps if omitted, while never altering enabled modes.
    for mode_idx in 0..space.mode_count() {
        if let Some(mode_id) = space.mode_id(mode_idx) {
            parsed.modes.entry(mode_id.to_owned()).or_default();
        }
    }
    let mask = space
        .compile_active_mask(&parsed)
        .map_err(|e| LabdError::BadRequest(format!("invalid solo sweep configuration: {e}")))?;
    parsed.schema_version = 1;
    parsed.updated_at = Timestamp::now().to_string();
    "lllab-solo-sweep-ui".clone_into(&mut parsed.updated_by);

    let path = cfg.solo_sweep_config_path();
    write_json_atomic(&path, &parsed)?;

    let (cosmo_synced, cosmo_error) = match cfg.solo_cosmo_host.as_deref() {
        None => (false, None),
        Some(host) => {
            let mut bytes = serde_json::to_vec_pretty(&parsed)?;
            bytes.push(b'\n');
            match push_config_json_to_cosmo(host, &bytes).await {
                Ok(()) => (true, None),
                Err(msg) => (false, Some(msg)),
            }
        }
    };
    let (active_grid_size, total_coherent_cells, mode_active_cells) = mask_stats(space, &mask);
    Ok(json!({
        "ok": true,
        "config": parsed,
        "activeGridSize": active_grid_size,
        "totalCoherentCells": total_coherent_cells,
        "modeActiveCells": mode_active_cells,
        "cosmoSynced": cosmo_synced,
        "cosmoError": cosmo_error,
    }))
}

/// `POST /api/solo/sync-cosmo` executing `scripts/sync-solo-wave6.sh` with a bounded timeout.
pub async fn sync_solo_from_cosmo(cfg: &LabdConfig) -> LabdResult<Value> {
    let Some(host) = cfg.solo_cosmo_host.as_deref() else {
        return Err(LabdError::BadRequest(
            "Cosmo sync is disabled in this environment (isolated data dir or LABLIFE_SOLO_COSMO_HOST=off)."
                .to_owned(),
        ));
    };
    let script_path = cfg.repo_root.join("scripts/sync-solo-wave6.sh");
    if !script_path.is_file() {
        return Err(LabdError::NotFound(format!(
            "sync script not found at {}",
            script_path.display()
        )));
    }
    let child = Command::new("sh")
        .arg(&script_path)
        .current_dir(&cfg.repo_root)
        .env("COSMO_HOST", host)
        .env("LLLAB_SOLO_DATA_DIR", &cfg.data_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("failed spawning sync script: {e}")))?;

    let output = tokio::time::timeout(COSMO_SYNC_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| {
            LabdError::Internal(anyhow::anyhow!(
                "Cosmo sync timed out after {}s",
                COSMO_SYNC_TIMEOUT.as_secs()
            ))
        })?
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("Cosmo sync failed: {e}")))?;

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let combined = [stderr.as_str(), stdout.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if !output.status.success() {
        return Err(LabdError::Internal(anyhow::anyhow!(
            "Cosmo sync exited with {}: {}",
            output.status,
            combined
        )));
    }
    Ok(json!({
        "ok": true,
        "output": combined,
        "syncedAt": Timestamp::now().to_string(),
    }))
}
