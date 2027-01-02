//! Continuous Solo Wave-6 sweep configuration (`GET`/`POST /api/solo/sweep-config`),
//! active-mask compilation, hardened atomic Cosmo SSH push, and bounded process-group-safe
//! pull sync (`POST /api/solo/sync-cosmo`).

use super::auto_sync::AutoSoloSyncStatus;
use super::option_perf::compute_solo_option_performance_scoped;
use super::sweep_proc::run_script_supervised;
use super::tuner::try_canonical_wave6_multi_mode_space;
use super::tuner_fit::load_surrogate_session;
use super::{resolve_bayes_status_path, resolve_solo_dbs_with_stamps};
use crate::cache::{LabdCache, read_json_value_blocking};
use crate::config::{LabdConfig, validate_cosmo_host, write_json_atomic};
use crate::error::{LabdError, LabdResult};
use crate::option_perf::OptionFamilyPerfWire;
use jiff::Timestamp;
use lablife_audience::solo_space::{canonical_solo_wave6_space, solo_wave6_default_sampler_config};
use lablife_lab::surrogate::{
    MultiModeActiveMask, MultiModeFactorSpace, MultiModeSamplerConfig, MultiModeSweepConfig,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::OwnedMutexGuard;

pub const SOLO_SWEEP_CONFIG_FILENAME: &str = "solo-sweep-config.json";
const COSMO_PUSH_TIMEOUT: Duration = Duration::from_secs(15);
const COSMO_SYNC_TIMEOUT: Duration = Duration::from_secs(60);

/// Single POSIX-quoted remote shell command passed as one argv token so OpenSSH's space-joining
/// never strips `set -eu` or splits `-c`. Uses `;` (never `&&`, which suppresses `set -e`),
/// verifies exact byte count before atomic `mv -f`, and cleans up temp files on any failure.
#[must_use]
pub fn build_remote_push_cmd(expected_len: usize) -> String {
    format!(
        "sh -c 'set -eu; D=\"${{COSMO_SOLO_DATA_DIR:-${{XDG_DATA_HOME:-$HOME/.local/share}}/lablife}}\"; mkdir -p \"$D\"; T=$(mktemp \"$D/.solo-sweep-config.json.tmp.XXXXXX\"); trap \"rm -f -- \\\"\\$T\\\"\" EXIT INT TERM; cat > \"$T\"; [ \"$(wc -c < \"$T\" | tr -d \"[:space:]\")\" -eq {expected_len} ]; mv -f \"$T\" \"$D/solo-sweep-config.json\"; trap - EXIT INT TERM'"
    )
}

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
pub fn serialize_wave6_space_meta() -> LabdResult<Value> {
    let def = canonical_solo_wave6_space();
    let space = try_canonical_wave6_multi_mode_space()?;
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
    Ok(json!({
        "sharedAxes": def.shared_axes,
        "totalCoherentCells": total_coherent,
        "modes": modes,
    }))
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

async fn read_sweep_config_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    space: &MultiModeFactorSpace,
) -> (MultiModeSweepConfig, bool, Option<String>) {
    let path = cfg.solo_sweep_config_path();
    let default_cfg = space.default_sweep_config(default_sampler());
    let cached = cache
        .json_files
        .get_or_load_path(&path, read_json_value_blocking)
        .await;
    let Some((raw_val, _)) = cached else {
        if path.exists() {
            return (
                default_cfg,
                true,
                Some("Existing solo-sweep-config.json is unreadable or invalid JSON.".to_owned()),
            );
        }
        return (default_cfg, false, None);
    };
    let parsed: MultiModeSweepConfig = match serde_json::from_value((*raw_val).clone()) {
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

/// Loads the active compiled mask via `LabdCache` (`None` if absent or invalid).
pub async fn load_active_sweep_mask_cached(
    cfg: &LabdConfig,
    cache: &LabdCache,
    space: &MultiModeFactorSpace,
) -> Option<MultiModeActiveMask> {
    let path = cfg.solo_sweep_config_path();
    let (raw_val, _) = cache
        .json_files
        .get_or_load_path(&path, read_json_value_blocking)
        .await?;
    let parsed: MultiModeSweepConfig = serde_json::from_value((*raw_val).clone()).ok()?;
    space.compile_active_mask(&parsed).ok()
}

/// `GET /api/solo/sweep-config?dataset=<key>`
pub async fn load_solo_sweep_config_response(
    cfg: &LabdConfig,
    cache: &LabdCache,
    requested_dataset: Option<&str>,
) -> LabdResult<Value> {
    load_solo_sweep_config_response_with_auto_sync(cfg, cache, requested_dataset, None).await
}

/// `GET /api/solo/sweep-config?dataset=<key>` including live background auto-sync status.
pub async fn load_solo_sweep_config_response_with_auto_sync(
    cfg: &LabdConfig,
    cache: &LabdCache,
    requested_dataset: Option<&str>,
    auto_sync: Option<AutoSoloSyncStatus>,
) -> LabdResult<Value> {
    let space = try_canonical_wave6_multi_mode_space()?;
    let (config, config_exists, config_error) = read_sweep_config_cached(cfg, cache, space).await;
    let mask = space
        .compile_active_mask(&config)
        .map_err(|e| LabdError::Internal(anyhow::anyhow!("default sweep mask invalid: {e}")))?;
    let (active_grid_size, total_coherent_cells, mode_active_cells) = mask_stats(space, &mask);

    let found = resolve_solo_dbs_with_stamps(cfg);
    let chosen = requested_dataset
        .and_then(|d| found.iter().find(|(k, _, _, _, _)| *k == d))
        .or_else(|| found.first());
    let ds_key = chosen.map(|&(k, _, _, _, _)| k);
    let status_fut = async {
        match ds_key.and_then(|k| resolve_bayes_status_path(cfg, &found, k)) {
            Some(p) => cache
                .json_files
                .get_or_load_path(&p, read_json_value_blocking)
                .await
                .map(|(v, _)| v)
                .filter(|v| v.is_object())
                .map(|v| (*v).clone()),
            None => None,
        }
    };
    let opt_perf_fut = async {
        match chosen {
            Some(&(k, _, _, ref db_path, _)) => {
                match load_surrogate_session(cache, k, db_path).await {
                    Ok(session) => session
                        .surrogate
                        .as_ref()
                        .map_or_else(BTreeMap::new, |surr| {
                            compute_solo_option_performance_scoped(
                                space,
                                surr,
                                &session.measured_by_cell,
                                Some(&mask),
                            )
                        }),
                    Err(err) => {
                        tracing::warn!(
                            dataset = k,
                            error = %err,
                            "solo option performance unavailable on /api/solo/sweep-config"
                        );
                        BTreeMap::<String, BTreeMap<String, OptionFamilyPerfWire>>::new()
                    }
                }
            }
            None => BTreeMap::new(),
        }
    };
    let (status, option_performance) = tokio::join!(status_fut, opt_perf_fut);

    let mut payload = json!({
        "config": config,
        "configExists": config_exists,
        "configError": config_error,
        "spaceMeta": serialize_wave6_space_meta()?,
        "status": status,
        "cosmoHost": cfg.solo_cosmo_host,
        "activeGridSize": active_grid_size,
        "totalCoherentCells": total_coherent_cells,
        "modeActiveCells": mode_active_cells,
        "optionPerformance": option_performance,
    });
    if let (Some(sync_status), Some(obj)) = (auto_sync, payload.as_object_mut()) {
        obj.insert("autoSync".to_owned(), serde_json::to_value(sync_status)?);
    }
    Ok(payload)
}

/// Builds the hardened SSH command pushing `solo-sweep-config.json` over stdin with exact byte
/// verification before atomic rename.
pub fn build_cosmo_push_ssh_command(host: &str, expected_len: usize) -> LabdResult<Command> {
    let safe_host = validate_cosmo_host(host).ok_or_else(|| {
        LabdError::BadRequest(format!(
            "invalid Cosmo host `{host}` (allowed: [A-Za-z0-9._@-], no leading '-')"
        ))
    })?;
    let mut cmd = Command::new("ssh");
    cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "--"])
        .arg(safe_host)
        .arg(build_remote_push_cmd(expected_len))
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}

async fn push_config_json_to_cosmo(host: &str, json_bytes: &[u8]) -> Result<(), String> {
    if json_bytes.is_empty() {
        return Err("refusing to push empty solo-sweep-config.json payload".to_owned());
    }
    let mut cmd =
        build_cosmo_push_ssh_command(host, json_bytes.len()).map_err(|e| e.to_string())?;
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn ssh to `{host}`: {e}"))?;

    let mut stdin = child.stdin.take();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let io_result = tokio::time::timeout(COSMO_PUSH_TIMEOUT, async {
        let write_fut = async {
            if let Some(mut s) = stdin.take() {
                let res = s.write_all(json_bytes).await;
                let shut = s.shutdown().await;
                res.and(shut)
            } else {
                Ok(())
            }
        };
        let out_fut = async {
            let mut buf = Vec::new();
            if let Some(mut r) = stdout.take() {
                let _ = r.read_to_end(&mut buf).await;
            }
            buf
        };
        let err_fut = async {
            let mut buf = Vec::new();
            if let Some(mut r) = stderr.take() {
                let _ = r.read_to_end(&mut buf).await;
            }
            buf
        };
        let (write_res, _out, err_buf) = tokio::join!(write_fut, out_fut, err_fut);
        let status = child.wait().await;
        (write_res, err_buf, status)
    })
    .await;

    let Ok((write_res, err_buf, status_res)) = io_result else {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(format!(
            "ssh push to `{host}` timed out after {}s",
            COSMO_PUSH_TIMEOUT.as_secs()
        ));
    };
    if let Err(err) = write_res {
        return Err(format!("failed streaming config JSON to `{host}`: {err}"));
    }
    let status = status_res.map_err(|e| format!("ssh push to `{host}` failed: {e}"))?;
    if !status.success() {
        let stderr_txt = String::from_utf8_lossy(&err_buf).trim().to_owned();
        let detail = if stderr_txt.is_empty() {
            format!("exit {status}")
        } else {
            stderr_txt
        };
        return Err(format!("Cosmo push failed: {detail}"));
    }
    Ok(())
}

/// `POST /api/solo/sweep-config` validating strictly, writing atomically locally on
/// `spawn_blocking`, and pushing atomically over SSH when `cfg.solo_cosmo_host` is configured.
pub async fn save_solo_sweep_config(cfg: &LabdConfig, input: Value) -> LabdResult<Value> {
    save_solo_sweep_config_locked(cfg, input, None).await
}

/// Cancellation-safe variant of `save_solo_sweep_config` holding `guard` inside the blocking
/// atomic disk write and across any subsequent Cosmo SSH push.
pub async fn save_solo_sweep_config_locked(
    cfg: &LabdConfig,
    input: Value,
    guard: Option<tokio::sync::OwnedMutexGuard<()>>,
) -> LabdResult<Value> {
    let space = try_canonical_wave6_multi_mode_space()?;
    let mut parsed: MultiModeSweepConfig = serde_json::from_value(input)
        .map_err(|e| LabdError::BadRequest(format!("invalid solo sweep config payload: {e}")))?;
    if parsed.schema_version != 1 {
        return Err(LabdError::BadRequest(format!(
            "unsupported solo sweep config schemaVersion {} (expected 1)",
            parsed.schema_version
        )));
    }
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
    let parsed_for_write = parsed.clone();
    let (_guard, write_res) = tokio::task::spawn_blocking(move || {
        let res = write_json_atomic(&path, &parsed_for_write);
        (guard, res)
    })
    .await
    .map_err(|e| LabdError::Internal(anyhow::anyhow!("sweep config write task failed: {e}")))?;
    write_res?;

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

/// `POST /api/solo/sync-cosmo` executing `scripts/sync-solo-wave6.sh` inside a detached
/// process-group supervisor holding `guard` until full teardown on exit, timeout, or disconnect.
pub async fn sync_solo_from_cosmo(
    cfg: &LabdConfig,
    guard: OwnedMutexGuard<()>,
) -> LabdResult<Value> {
    sync_solo_from_cosmo_stem(cfg, guard, None).await
}

/// Supervised Cosmo sync passing an explicit validated `SOLO_BAYES_DB_STEM` when known and
/// verifying the synced SQLite file exists and is non-empty on disk afterwards.
pub async fn sync_solo_from_cosmo_stem(
    cfg: &LabdConfig,
    guard: OwnedMutexGuard<()>,
    db_stem: Option<&str>,
) -> LabdResult<Value> {
    let Some(host) = cfg.solo_cosmo_host.as_deref() else {
        return Err(LabdError::BadRequest(
            "Cosmo sync is disabled in this environment (isolated data dir or LABLIFE_SOLO_COSMO_HOST=off)."
                .to_owned(),
        ));
    };
    let safe_host = validate_cosmo_host(host)
        .ok_or_else(|| LabdError::BadRequest(format!("invalid Cosmo host `{host}`")))?;
    let safe_stem = match db_stem {
        Some(stem) => {
            if matches!(stem, "solo-bayes-wave65" | "solo-bayes-wave6") {
                Some(stem)
            } else {
                return Err(LabdError::BadRequest(format!(
                    "unsupported solo DB stem `{stem}`"
                )));
            }
        }
        None => None,
    };
    let script_path = cfg.repo_root.join("scripts/sync-solo-wave6.sh");
    if !script_path.is_file() {
        return Err(LabdError::NotFound(format!(
            "sync script not found at {}",
            script_path.display()
        )));
    }
    let mut cmd = Command::new("sh");
    cmd.arg(&script_path)
        .current_dir(&cfg.repo_root)
        .env("COSMO_HOST", safe_host)
        .env("LLLAB_SOLO_DATA_DIR", &cfg.data_dir);
    if let Some(stem) = safe_stem {
        cmd.env("SOLO_BAYES_DB_STEM", stem);
    }

    let (status, out_buf, err_buf) = run_script_supervised(cmd, COSMO_SYNC_TIMEOUT, guard).await?;
    let stderr_txt = String::from_utf8_lossy(&err_buf).trim().to_owned();
    let stdout_txt = String::from_utf8_lossy(&out_buf).trim().to_owned();
    let combined = [stderr_txt.as_str(), stdout_txt.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if !status.success() {
        return Err(LabdError::Internal(anyhow::anyhow!(
            "Cosmo sync exited with {status}: {combined}"
        )));
    }
    if let Some(stem) = safe_stem {
        let synced_path = cfg.data_dir.join(format!("{stem}.sqlite"));
        let ok = std::fs::metadata(&synced_path).is_ok_and(|m| m.is_file() && m.len() > 0);
        if !ok {
            return Err(LabdError::Internal(anyhow::anyhow!(
                "Cosmo sync exited 0 but expected DB `{}` is missing or empty",
                synced_path.display()
            )));
        }
    }
    Ok(json!({
        "ok": true,
        "output": combined,
        "syncedAt": Timestamp::now().to_string(),
    }))
}

#[cfg(test)]
#[path = "sweep_tests.rs"]
mod tests;
