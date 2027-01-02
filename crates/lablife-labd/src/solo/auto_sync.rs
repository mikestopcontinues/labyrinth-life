//! Automatic background Cosmo -> Mac Solo sync with zero-waste SSH change detection,
//! persisted pre-sync probe state, lock serialization against manual syncs, WAL pull throttling,
//! exponential offline backoff, and `ShutdownGuard` cancellation safety.

#[path = "auto_sync_probe.rs"]
mod probe;

pub use probe::{
    AUTO_SYNC_STATE_FILENAME, LocalSoloState, PersistedSyncState, RemoteSoloProbe, SkipReason,
    SyncDecision, SyncReason, auto_sync_state_path, build_cosmo_probe_ssh_command,
    build_remote_probe_cmd, clear_persisted_sync_probe, compute_backoff, decide_solo_sync,
    load_persisted_sync_state, parse_remote_probe, read_local_solo_state, run_cosmo_probe,
    save_persisted_sync_state,
};

use super::sweep::sync_solo_from_cosmo_stem;
use crate::config::LabdConfig;
use jiff::Timestamp;
use lablife_store::io::ShutdownGuard;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::sync::OwnedMutexGuard;

pub const AUTO_SOLO_SYNC_ENV: &str = "LABLIFE_AUTO_SOLO_SYNC";
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(60);
pub const DEFAULT_INITIAL_DELAY: Duration = Duration::from_secs(5);
pub const DEFAULT_MAX_BACKOFF: Duration = Duration::from_secs(300);
pub const DEFAULT_PROBE_TIMEOUT: Duration = Duration::from_secs(10);
pub const DEFAULT_WAL_PULL_COOLDOWN_SECS: i64 = 300;

const SHUTDOWN_SLICE: Duration = Duration::from_millis(200);

/// Returns `true` when `LABLIFE_AUTO_SOLO_SYNC` does not explicitly disable auto-sync.
#[must_use]
pub fn is_auto_solo_sync_enabled_value(raw: Option<&str>) -> bool {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    !matches!(
        val.to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

/// Auto-sync runs only when a Cosmo host is configured and `LABLIFE_AUTO_SOLO_SYNC` is not off.
#[must_use]
pub fn should_enable_auto_solo_sync(cfg: &LabdConfig) -> bool {
    if cfg.solo_cosmo_host.is_none() {
        return false;
    }
    let env_val = std::env::var(AUTO_SOLO_SYNC_ENV).ok();
    is_auto_solo_sync_enabled_value(env_val.as_deref())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSyncState {
    Disabled,
    Idle,
    Checking,
    Syncing,
    UpToDate,
    Synced,
    Offline,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSoloSyncStatus {
    pub enabled: bool,
    pub state: AutoSyncState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_checked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_remote_iteration: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub poll_interval_secs: u64,
}

impl AutoSoloSyncStatus {
    #[must_use]
    pub fn initial(enabled: bool, poll_interval_secs: u64) -> Self {
        Self {
            enabled,
            state: if enabled {
                AutoSyncState::Idle
            } else {
                AutoSyncState::Disabled
            },
            last_checked_at: None,
            last_synced_at: None,
            last_remote_iteration: None,
            last_error: None,
            poll_interval_secs,
        }
    }
}

/// Shared runtime status and persisted pre-sync probe state for background + manual solo syncs.
pub struct AutoSoloSyncTracker {
    enabled: bool,
    status: StdMutex<AutoSoloSyncStatus>,
    /// Tracks settled coarse health separately from transient `Checking` so `offline -> checking ->
    /// offline` never flaps `liveSync` fingerprints.
    settled_health: StdMutex<&'static str>,
    last_synced_probe: StdMutex<Option<RemoteSoloProbe>>,
    last_wal_pull_epoch_secs: StdMutex<Option<i64>>,
    consecutive_failures: StdMutex<u32>,
}

impl AutoSoloSyncTracker {
    #[must_use]
    pub fn new(enabled: bool, poll_interval_secs: u64) -> Self {
        Self {
            enabled,
            status: StdMutex::new(AutoSoloSyncStatus::initial(enabled, poll_interval_secs)),
            settled_health: StdMutex::new(if enabled { "online" } else { "disabled" }),
            last_synced_probe: StdMutex::new(None),
            last_wal_pull_epoch_secs: StdMutex::new(None),
            consecutive_failures: StdMutex::new(0),
        }
    }

    /// Initializes tracker from `<data_dir>/.solo-auto-sync-state.json` when present.
    #[must_use]
    pub fn open_from_dir(data_dir: &Path, enabled: bool, poll_interval_secs: u64) -> Self {
        let tracker = Self::new(enabled, poll_interval_secs);
        if let Some(persisted) = load_persisted_sync_state(data_dir) {
            if let Some(probe) = persisted.last_synced_probe {
                if let Some(iter) = probe.iteration {
                    tracker
                        .status
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .last_remote_iteration = Some(iter);
                }
                *tracker
                    .last_synced_probe
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(probe);
            }
            if let Some(ts) = persisted.last_synced_at {
                tracker
                    .status
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .last_synced_at = Some(ts);
            }
            *tracker
                .last_wal_pull_epoch_secs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                persisted.last_wal_pull_epoch_secs;
        }
        tracker
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[must_use]
    pub fn snapshot(&self) -> AutoSoloSyncStatus {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Coarse fingerprint string for `liveSync` (`screens.solo`): uses settled health (ignoring
    /// transient `Checking`) and `lastSyncedAt` (never `lastCheckedAt`) so UI never flaps.
    #[must_use]
    pub fn fingerprint_part(&self) -> String {
        let coarse = *self
            .settled_health
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let synced = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .last_synced_at
            .clone()
            .unwrap_or_else(|| "none".to_owned());
        format!("auto-sync:{coarse}:{synced}")
    }

    #[must_use]
    pub fn last_synced_probe(&self) -> Option<RemoteSoloProbe> {
        self.last_synced_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    #[must_use]
    pub fn last_wal_pull_epoch_secs(&self) -> Option<i64> {
        *self
            .last_wal_pull_epoch_secs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn set_state(&self, state: AutoSyncState) {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .state = state;
        match state {
            AutoSyncState::Disabled => {
                *self
                    .settled_health
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = "disabled";
            }
            AutoSyncState::Syncing => {
                *self
                    .settled_health
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = "syncing";
            }
            AutoSyncState::Offline | AutoSyncState::Error => {
                *self
                    .settled_health
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = "offline";
            }
            AutoSyncState::Idle | AutoSyncState::UpToDate | AutoSyncState::Synced => {
                *self
                    .settled_health
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = "online";
            }
            // Keep prior settled health during transient `Checking`.
            AutoSyncState::Checking => {}
        }
    }

    fn record_up_to_date(&self, checked_at: String, probe: RemoteSoloProbe, keep_prev_probe: bool) {
        let mut st = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st.state = AutoSyncState::UpToDate;
        st.last_checked_at = Some(checked_at);
        if probe.iteration.is_some() {
            st.last_remote_iteration = probe.iteration;
        }
        st.last_error = None;
        drop(st);
        *self
            .settled_health
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = "online";
        if !keep_prev_probe {
            *self
                .last_synced_probe
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(probe);
        }
        *self
            .consecutive_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = 0;
    }

    fn record_sync_success(
        &self,
        data_dir: &Path,
        synced_at: String,
        pre_sync_probe: Option<RemoteSoloProbe>,
        is_wal_only: bool,
        now_epoch_secs: i64,
    ) {
        let next_wal_ts = if is_wal_only {
            Some(now_epoch_secs)
        } else {
            self.last_wal_pull_epoch_secs()
        };
        let mut st = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st.state = if self.enabled {
            AutoSyncState::Synced
        } else {
            AutoSyncState::Disabled
        };
        st.last_checked_at = Some(synced_at.clone());
        st.last_synced_at = Some(synced_at.clone());
        if let Some(iter) = pre_sync_probe.as_ref().and_then(|p| p.iteration) {
            st.last_remote_iteration = Some(iter);
        }
        st.last_error = None;
        drop(st);
        *self
            .settled_health
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            if self.enabled { "online" } else { "disabled" };
        self.last_synced_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone_from(&pre_sync_probe);
        *self
            .last_wal_pull_epoch_secs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = next_wal_ts;
        *self
            .consecutive_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = 0;

        if pre_sync_probe.is_some() {
            let persisted = PersistedSyncState {
                last_synced_probe: pre_sync_probe,
                last_synced_at: Some(synced_at),
                last_wal_pull_epoch_secs: next_wal_ts,
            };
            if let Err(err) = save_persisted_sync_state(data_dir, &persisted) {
                tracing::warn!(error = %err, "failed persisting solo auto-sync probe sidecar");
            }
        } else {
            clear_persisted_sync_probe(data_dir);
        }
    }

    /// Updates state and persists the **pre-sync** probe after manual `POST /api/solo/sync-cosmo`
    /// succeeds (or clears the sidecar if the pre-sync probe failed so the next tick re-verifies).
    pub fn record_manual_sync_success(
        &self,
        data_dir: &Path,
        synced_at: String,
        pre_sync_probe: Option<RemoteSoloProbe>,
    ) {
        self.record_sync_success(
            data_dir,
            synced_at,
            pre_sync_probe,
            false,
            Timestamp::now().as_second(),
        );
    }

    fn record_failure(&self, state: AutoSyncState, checked_at: String, error: String) -> u32 {
        let mut st = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st.state = state;
        st.last_checked_at = Some(checked_at);
        st.last_error = Some(error);
        drop(st);
        *self
            .settled_health
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = "offline";
        let mut fails = self
            .consecutive_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *fails = fails.saturating_add(1);
        *fails
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AutoSyncConfig {
    pub poll_interval: Duration,
    pub initial_delay: Duration,
    pub max_backoff: Duration,
    pub probe_timeout: Duration,
    pub wal_pull_cooldown_secs: i64,
}

impl Default for AutoSyncConfig {
    fn default() -> Self {
        Self {
            poll_interval: DEFAULT_POLL_INTERVAL,
            initial_delay: DEFAULT_INITIAL_DELAY,
            max_backoff: DEFAULT_MAX_BACKOFF,
            probe_timeout: DEFAULT_PROBE_TIMEOUT,
            wal_pull_cooldown_secs: DEFAULT_WAL_PULL_COOLDOWN_SECS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickOutcome {
    SkippedBusy,
    UpToDate,
    Synced,
    Offline { consecutive_failures: u32 },
    SyncError { consecutive_failures: u32 },
}

/// Runs one serialized auto-sync check+pull cycle using injected `probe_fn` and `sync_fn`
/// so tests exercise change detection, WAL throttling, lock contention, and backoff cleanly.
pub async fn run_auto_sync_tick<P, PFut, S, SFut>(
    data_dir: &Path,
    sync_lock: &Arc<tokio::sync::Mutex<()>>,
    tracker: &AutoSoloSyncTracker,
    wal_cooldown_secs: i64,
    probe_fn: P,
    sync_fn: S,
) -> TickOutcome
where
    P: FnOnce() -> PFut,
    PFut: std::future::Future<Output = Result<RemoteSoloProbe, String>>,
    S: FnOnce(String, OwnedMutexGuard<()>) -> SFut,
    SFut: std::future::Future<Output = Result<String, String>>,
{
    let Ok(guard) = Arc::clone(sync_lock).try_lock_owned() else {
        tracing::debug!("auto solo sync skipped: manual sync already in flight");
        return TickOutcome::SkippedBusy;
    };
    let now = Timestamp::now();
    let checked_at = now.to_string();
    let now_epoch = now.as_second();
    tracker.set_state(AutoSyncState::Checking);
    let remote = match probe_fn().await {
        Ok(p) => p,
        Err(err) => {
            let fails = tracker.record_failure(AutoSyncState::Offline, checked_at, err.clone());
            if fails == 1 {
                tracing::warn!(error = %err, "auto solo sync: Cosmo unreachable; backing off");
            } else {
                tracing::debug!(error = %err, fails, "auto solo sync: Cosmo still unreachable");
            }
            return TickOutcome::Offline {
                consecutive_failures: fails,
            };
        }
    };

    let Some(stem) = remote.stem.clone() else {
        tracker.record_up_to_date(checked_at, remote, false);
        return TickOutcome::UpToDate;
    };

    let local = read_local_solo_state(data_dir, &stem);
    let last_synced = tracker.last_synced_probe();
    let last_wal_pull = tracker.last_wal_pull_epoch_secs();
    match decide_solo_sync(
        &remote,
        &local,
        last_synced.as_ref(),
        last_wal_pull,
        now_epoch,
        wal_cooldown_secs,
    ) {
        SyncDecision::Skip(reason) => {
            if matches!(
                reason,
                SkipReason::LocalNewer | SkipReason::LocalHasUncheckpointedWal
            ) {
                tracing::warn!(?reason, stem = %stem, iteration = ?remote.iteration, "auto solo sync skipped to protect local DB");
            } else {
                tracing::debug!(?reason, stem = %stem, iteration = ?remote.iteration, "auto solo sync skipped");
            }
            let keep_prev = matches!(
                reason,
                SkipReason::WalPullThrottled
                    | SkipReason::LocalNewer
                    | SkipReason::LocalHasUncheckpointedWal
            );
            tracker.record_up_to_date(checked_at, remote, keep_prev);
            TickOutcome::UpToDate
        }
        SyncDecision::Sync(reason) => {
            tracing::info!(?reason, stem = %stem, iteration = ?remote.iteration, "auto solo sync starting");
            let is_wal_only = reason == SyncReason::RemoteDbOrWalChanged;
            tracker.set_state(AutoSyncState::Syncing);
            match sync_fn(stem.clone(), guard).await {
                Ok(synced_at) => {
                    tracing::info!(stem = %stem, iteration = ?remote.iteration, "auto solo sync complete");
                    tracker.record_sync_success(
                        data_dir,
                        synced_at,
                        Some(remote),
                        is_wal_only,
                        now_epoch,
                    );
                    TickOutcome::Synced
                }
                Err(err) => {
                    let fails =
                        tracker.record_failure(AutoSyncState::Error, checked_at, err.clone());
                    if fails == 1 {
                        tracing::warn!(error = %err, stem = %stem, "auto solo sync transfer failed; backing off");
                    } else {
                        tracing::debug!(error = %err, fails, stem = %stem, "auto solo sync transfer retry failed");
                    }
                    TickOutcome::SyncError {
                        consecutive_failures: fails,
                    }
                }
            }
        }
    }
}

async fn sleep_or_shutdown(shutdown: &ShutdownGuard, duration: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + duration;
    while !shutdown.is_triggered() {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return false;
        }
        let step = (deadline - now).min(SHUTDOWN_SLICE);
        tokio::time::sleep(step).await;
    }
    true
}

/// Spawns the background Cosmo -> Mac Solo sync loop wired cleanly to `ShutdownGuard`.
pub fn spawn_auto_solo_sync(
    cfg: LabdConfig,
    sync_lock: Arc<tokio::sync::Mutex<()>>,
    tracker: Arc<AutoSoloSyncTracker>,
    shutdown: ShutdownGuard,
    sync_cfg: AutoSyncConfig,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Some(host) = cfg.solo_cosmo_host.clone() else {
            return;
        };
        if sleep_or_shutdown(&shutdown, sync_cfg.initial_delay).await {
            return;
        }
        loop {
            if shutdown.is_triggered() {
                break;
            }
            let tick_cfg = cfg.clone();
            let probe_host = host.clone();
            let probe_timeout = sync_cfg.probe_timeout;
            let tick = async {
                run_auto_sync_tick(
                    &cfg.data_dir,
                    &sync_lock,
                    &tracker,
                    sync_cfg.wal_pull_cooldown_secs,
                    || run_cosmo_probe(&probe_host, probe_timeout),
                    |stem, guard| async move {
                        let res = sync_solo_from_cosmo_stem(&tick_cfg, guard, Some(&stem))
                            .await
                            .map_err(|e| e.to_string())?;
                        let synced_at = res
                            .get("syncedAt")
                            .and_then(Value::as_str)
                            .map_or_else(|| Timestamp::now().to_string(), ToOwned::to_owned);
                        Ok(synced_at)
                    },
                )
                .await
            };
            let wait_dur = tokio::select! {
                outcome = tick => match outcome {
                    TickOutcome::Offline { consecutive_failures }
                    | TickOutcome::SyncError { consecutive_failures } => {
                        compute_backoff(sync_cfg.poll_interval, sync_cfg.max_backoff, consecutive_failures)
                    }
                    TickOutcome::SkippedBusy | TickOutcome::UpToDate | TickOutcome::Synced => {
                        sync_cfg.poll_interval
                    }
                },
                () = async {
                    while !shutdown.is_triggered() {
                        tokio::time::sleep(SHUTDOWN_SLICE).await;
                    }
                } => break,
            };
            if sleep_or_shutdown(&shutdown, wait_dur).await {
                break;
            }
        }
        tracing::info!("auto solo sync stopped cleanly");
    })
}

#[cfg(test)]
#[path = "auto_sync_tests.rs"]
mod tests;
