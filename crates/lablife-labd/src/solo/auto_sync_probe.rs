//! Lightweight SSH change-detection probe, local sidecar comparison, persisted probe state,
//! and pure sync decision logic for automatic Cosmo -> Mac Solo sync (excludes `.sqlite-shm`).

use crate::config::{validate_cosmo_host, write_json_atomic};
use crate::error::LabdResult;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

pub const AUTO_SYNC_STATE_FILENAME: &str = ".solo-auto-sync-state.json";

/// Snapshot returned by the lightweight remote SSH probe (excludes `.sqlite-shm`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSoloProbe {
    pub stem: Option<String>,
    pub db_stat: Option<String>,
    pub wal_stat: Option<String>,
    pub status_stat: Option<String>,
    pub iteration: Option<u64>,
    pub updated_at: Option<String>,
    pub state: Option<String>,
}

/// Persisted sidecar recording the **pre-sync** remote probe after a successful pull so
/// daemon restarts and manual syncs never misclassify a newer mid-batch WAL as already synced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedSyncState {
    pub last_synced_probe: Option<RemoteSoloProbe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_wal_pull_epoch_secs: Option<i64>,
}

#[must_use]
pub fn auto_sync_state_path(data_dir: &Path) -> PathBuf {
    data_dir.join(AUTO_SYNC_STATE_FILENAME)
}

#[must_use]
pub fn load_persisted_sync_state(data_dir: &Path) -> Option<PersistedSyncState> {
    let txt = std::fs::read_to_string(auto_sync_state_path(data_dir)).ok()?;
    serde_json::from_str(&txt).ok()
}

pub fn save_persisted_sync_state(data_dir: &Path, state: &PersistedSyncState) -> LabdResult<()> {
    write_json_atomic(&auto_sync_state_path(data_dir), state)
}

pub fn clear_persisted_sync_probe(data_dir: &Path) {
    let path = auto_sync_state_path(data_dir);
    let _ = std::fs::remove_file(path);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSoloState {
    pub db_exists_nonempty: bool,
    pub has_nonempty_wal: bool,
    pub iteration: Option<u64>,
    pub updated_at: Option<String>,
    pub state: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    NoRemoteDb,
    UpToDate,
    LocalNewer,
    LocalHasUncheckpointedWal,
    WalPullThrottled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncReason {
    LocalDbMissing,
    LocalStatusMissing,
    RemoteDbOrWalChanged,
    StatusChanged,
    UnverifiableColdStart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncDecision {
    Skip(SkipReason),
    Sync(SyncReason),
}

/// Single POSIX-quoted remote probe command checking `solo-bayes-wave65` (fallback `wave6`),
/// `.sqlite` + `.sqlite-wal` size:mtime (never `.sqlite-shm`), and status JSON metadata.
#[must_use]
pub fn build_remote_probe_cmd() -> &'static str {
    "sh -c 'set -eu; \
D=\"${COSMO_SOLO_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/lablife}\"; \
if [ -f \"$D/solo-bayes-wave65.sqlite\" ]; then S=solo-bayes-wave65; \
elif [ -f \"$D/solo-bayes-wave6.sqlite\" ]; then S=solo-bayes-wave6; \
else printf \"stem=none\\n\"; exit 0; fi; \
fstat() { if [ -f \"$1\" ]; then stat -c \"%s:%Y\" \"$1\" 2>/dev/null || stat -f \"%z:%m\" \"$1\" 2>/dev/null || printf \"present\"; else printf \"missing\"; fi; }; \
printf \"stem=%s\\n\" \"$S\"; \
printf \"db_stat=%s\\n\" \"$(fstat \"$D/$S.sqlite\")\"; \
printf \"wal_stat=%s\\n\" \"$(fstat \"$D/$S.sqlite-wal\")\"; \
printf \"status_stat=%s\\n\" \"$(fstat \"$D/$S-status.json\")\"; \
ST=\"$D/$S-status.json\"; \
if [ -f \"$ST\" ]; then \
  if command -v python3 >/dev/null 2>&1; then \
    python3 -c \"import json,sys; d=json.load(open(sys.argv[1])); print(\\\"iteration=%s\\\" % d.get(\\\"iteration\\\",\\\"\\\")); print(\\\"updated_at=%s\\\" % d.get(\\\"updatedAt\\\",\\\"\\\")); print(\\\"state=%s\\\" % d.get(\\\"state\\\",\\\"\\\"))\" \"$ST\" 2>/dev/null || true; \
  elif command -v jq >/dev/null 2>&1; then \
    jq -r \"\\\"iteration=\\\\(.iteration // \\\"\\\")\\\",\\\"updated_at=\\\\(.updatedAt // \\\"\\\")\\\",\\\"state=\\\\(.state // \\\"\\\")\\\"\" \"$ST\" 2>/dev/null || true; \
  fi; \
fi'"
}

fn non_empty_opt(raw: Option<&String>) -> Option<String> {
    let s = raw?.trim();
    if s.is_empty() || s == "missing" || s == "none" {
        None
    } else {
        Some(s.to_owned())
    }
}

/// Parses `key=value` output emitted by `build_remote_probe_cmd`.
#[must_use]
pub fn parse_remote_probe(stdout: &str) -> Option<RemoteSoloProbe> {
    let mut kv = BTreeMap::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            kv.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }
    let stem_raw = kv.get("stem")?;
    let stem = non_empty_opt(Some(stem_raw));
    let iteration = kv.get("iteration").and_then(|s| s.parse::<u64>().ok());
    Some(RemoteSoloProbe {
        stem,
        db_stat: non_empty_opt(kv.get("db_stat")),
        wal_stat: non_empty_opt(kv.get("wal_stat")),
        status_stat: non_empty_opt(kv.get("status_stat")),
        iteration,
        updated_at: non_empty_opt(kv.get("updated_at")),
        state: non_empty_opt(kv.get("state")),
    })
}

/// Reads local `<stem>.sqlite`, non-empty WAL presence, and `<stem>-status.json` metadata cleanly.
#[must_use]
pub fn read_local_solo_state(data_dir: &Path, stem: &str) -> LocalSoloState {
    let db_path = data_dir.join(format!("{stem}.sqlite"));
    let wal_path = data_dir.join(format!("{stem}.sqlite-wal"));
    let db_exists_nonempty = std::fs::metadata(&db_path).is_ok_and(|m| m.is_file() && m.len() > 0);
    let has_nonempty_wal = std::fs::metadata(&wal_path).is_ok_and(|m| m.is_file() && m.len() > 0);
    let status_path = data_dir.join(format!("{stem}-status.json"));
    let parsed: Option<Value> = std::fs::read_to_string(&status_path)
        .ok()
        .and_then(|txt| serde_json::from_str(&txt).ok());
    let iteration = parsed
        .as_ref()
        .and_then(|v| v.get("iteration"))
        .and_then(Value::as_u64);
    let updated_at = parsed
        .as_ref()
        .and_then(|v| v.get("updatedAt"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let state = parsed
        .as_ref()
        .and_then(|v| v.get("state"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    LocalSoloState {
        db_exists_nonempty,
        has_nonempty_wal,
        iteration,
        updated_at,
        state,
    }
}

/// Pure zero-waste sync decision protecting newer local DBs, throttling WAL-only mid-batch
/// pulls (`wal_cooldown_secs`), and syncing immediately on status JSON advances.
#[must_use]
pub fn decide_solo_sync(
    remote: &RemoteSoloProbe,
    local: &LocalSoloState,
    last_synced: Option<&RemoteSoloProbe>,
    last_wal_pull_epoch_secs: Option<i64>,
    now_epoch_secs: i64,
    wal_cooldown_secs: i64,
) -> SyncDecision {
    if remote.stem.is_none() {
        return SyncDecision::Skip(SkipReason::NoRemoteDb);
    }
    if !local.db_exists_nonempty {
        return SyncDecision::Sync(SyncReason::LocalDbMissing);
    }
    if let (Some(r), Some(l)) = (remote.iteration, local.iteration)
        && r < l
    {
        return SyncDecision::Skip(SkipReason::LocalNewer);
    }
    let status_advanced_vs_local = match (remote.iteration, local.iteration) {
        (Some(r), Some(l)) => {
            r > l || remote.updated_at != local.updated_at || remote.state != local.state
        }
        (Some(_), None) => true,
        (None, _) => remote.updated_at != local.updated_at && remote.updated_at.is_some(),
    };
    if local.has_nonempty_wal && !status_advanced_vs_local {
        return SyncDecision::Skip(SkipReason::LocalHasUncheckpointedWal);
    }
    if let Some(prev) = last_synced
        && prev.stem == remote.stem
    {
        if prev.status_stat != remote.status_stat
            || prev.iteration != remote.iteration
            || prev.updated_at != remote.updated_at
            || prev.state != remote.state
        {
            return SyncDecision::Sync(SyncReason::StatusChanged);
        }
        if prev.db_stat != remote.db_stat || prev.wal_stat != remote.wal_stat {
            if let Some(last_ts) = last_wal_pull_epoch_secs
                && now_epoch_secs.saturating_sub(last_ts) < wal_cooldown_secs
            {
                return SyncDecision::Skip(SkipReason::WalPullThrottled);
            }
            return SyncDecision::Sync(SyncReason::RemoteDbOrWalChanged);
        }
        return SyncDecision::Skip(SkipReason::UpToDate);
    }
    // Cold-start comparison against local sidecar JSON avoids a redundant 73 MB transfer on restart.
    let remote_has_status = remote.iteration.is_some() || remote.updated_at.is_some();
    if remote_has_status {
        let local_has_status = local.iteration.is_some() || local.updated_at.is_some();
        if !local_has_status {
            return SyncDecision::Sync(SyncReason::LocalStatusMissing);
        }
        if status_advanced_vs_local {
            return SyncDecision::Sync(SyncReason::StatusChanged);
        }
        return SyncDecision::Skip(SkipReason::UpToDate);
    }
    SyncDecision::Sync(SyncReason::UnverifiableColdStart)
}

/// Computes capped exponential backoff for consecutive probe/sync failures.
#[must_use]
pub fn compute_backoff(
    base: Duration,
    max_backoff: Duration,
    consecutive_failures: u32,
) -> Duration {
    if consecutive_failures == 0 {
        return base;
    }
    let shift = consecutive_failures.saturating_sub(1).min(6);
    let factor = 1u32 << shift;
    base.saturating_mul(factor).min(max_backoff)
}

/// Builds the lightweight non-interactive SSH probe command (`BatchMode=yes`, `ConnectTimeout=4`).
pub fn build_cosmo_probe_ssh_command(host: &str) -> LabdResult<Command> {
    let safe_host = validate_cosmo_host(host).ok_or_else(|| {
        crate::error::LabdError::BadRequest(format!(
            "invalid Cosmo host `{host}` (allowed: [A-Za-z0-9._@-], no leading '-')"
        ))
    })?;
    let mut cmd = Command::new("ssh");
    cmd.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=4", "--"])
        .arg(safe_host)
        .arg(build_remote_probe_cmd())
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}

pub async fn run_cosmo_probe(host: &str, timeout: Duration) -> Result<RemoteSoloProbe, String> {
    let mut cmd = build_cosmo_probe_ssh_command(host).map_err(|e| e.to_string())?;
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed spawning ssh probe to `{host}`: {e}"))?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let res = tokio::time::timeout(timeout, async {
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
        let (out_buf, err_buf) = tokio::join!(out_fut, err_fut);
        let status = child.wait().await;
        (out_buf, err_buf, status)
    })
    .await;

    let Ok((out_buf, err_buf, status_res)) = res else {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return Err(format!(
            "ssh probe to `{host}` timed out after {}s",
            timeout.as_secs()
        ));
    };
    let status = status_res.map_err(|e| format!("ssh probe wait failed: {e}"))?;
    if !status.success() {
        let err_txt = String::from_utf8_lossy(&err_buf).trim().to_owned();
        let detail = if err_txt.is_empty() {
            format!("exit {status}")
        } else {
            err_txt
        };
        return Err(detail);
    }
    let out_txt = String::from_utf8_lossy(&out_buf);
    parse_remote_probe(&out_txt)
        .ok_or_else(|| "remote probe returned unparseable output".to_owned())
}
