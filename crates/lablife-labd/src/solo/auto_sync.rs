//! Automatic background Cosmo -> Mac Solo sync with zero-waste SSH change detection,
//! lock serialization against manual syncs, exponential offline backoff, and `ShutdownGuard`
//! cancellation safety.

#[path = "auto_sync_probe.rs"]
mod probe;

pub use probe::{
    LocalSoloState, RemoteSoloProbe, SkipReason, SyncDecision, SyncReason,
    build_cosmo_probe_ssh_command, build_remote_probe_cmd, compute_backoff, decide_solo_sync,
    parse_remote_probe, read_local_solo_state,
};

use super::sweep::sync_solo_from_cosmo;
use crate::config::LabdConfig;
use jiff::Timestamp;
use lablife_store::io::ShutdownGuard;
use probe::run_cosmo_probe;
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

/// Auto-sync runs only when a Cosmo host is configured (default data dir or explicit
/// `LABLIFE_SOLO_COSMO_HOST`) and `LABLIFE_AUTO_SOLO_SYNC` is not set to disable it.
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

/// Shared runtime status and last-seen remote probe state for background + manual solo syncs.
pub struct AutoSoloSyncTracker {
    enabled: bool,
    status: StdMutex<AutoSoloSyncStatus>,
    last_synced_probe: StdMutex<Option<RemoteSoloProbe>>,
    consecutive_failures: StdMutex<u32>,
}

impl AutoSoloSyncTracker {
    #[must_use]
    pub fn new(enabled: bool, poll_interval_secs: u64) -> Self {
        Self {
            enabled,
            status: StdMutex::new(AutoSoloSyncStatus::initial(enabled, poll_interval_secs)),
            last_synced_probe: StdMutex::new(None),
            consecutive_failures: StdMutex::new(0),
        }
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

    #[must_use]
    pub fn last_synced_probe(&self) -> Option<RemoteSoloProbe> {
        self.last_synced_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn set_state(&self, state: AutoSyncState) {
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .state = state;
    }

    fn record_up_to_date(&self, checked_at: String, probe: RemoteSoloProbe) {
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
            .last_synced_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(probe);
        *self
            .consecutive_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = 0;
    }

    fn record_auto_sync_success(&self, synced_at: String, probe: RemoteSoloProbe) {
        let mut st = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st.state = AutoSyncState::Synced;
        st.last_checked_at = Some(synced_at.clone());
        st.last_synced_at = Some(synced_at);
        if probe.iteration.is_some() {
            st.last_remote_iteration = probe.iteration;
        }
        st.last_error = None;
        drop(st);
        *self
            .last_synced_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(probe);
        *self
            .consecutive_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = 0;
    }

    /// Updates `last_synced_at` when a manual `POST /api/solo/sync-cosmo` completes cleanly.
    pub fn record_manual_sync_success(&self, synced_at: String) {
        let mut st = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st.state = AutoSyncState::Synced;
        st.last_synced_at = Some(synced_at);
        st.last_error = None;
        drop(st);
        *self
            .last_synced_probe
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        *self
            .consecutive_failures
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = 0;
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
}

impl Default for AutoSyncConfig {
    fn default() -> Self {
        Self {
            poll_interval: DEFAULT_POLL_INTERVAL,
            initial_delay: DEFAULT_INITIAL_DELAY,
            max_backoff: DEFAULT_MAX_BACKOFF,
            probe_timeout: DEFAULT_PROBE_TIMEOUT,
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
/// so tests exercise change detection, lock contention, and backoff deterministically.
pub async fn run_auto_sync_tick<P, PFut, S, SFut>(
    data_dir: &Path,
    sync_lock: &Arc<tokio::sync::Mutex<()>>,
    tracker: &AutoSoloSyncTracker,
    probe_fn: P,
    sync_fn: S,
) -> TickOutcome
where
    P: FnOnce() -> PFut,
    PFut: std::future::Future<Output = Result<RemoteSoloProbe, String>>,
    S: FnOnce(OwnedMutexGuard<()>) -> SFut,
    SFut: std::future::Future<Output = Result<String, String>>,
{
    let Ok(guard) = Arc::clone(sync_lock).try_lock_owned() else {
        tracing::debug!("auto solo sync skipped: manual sync already in flight");
        return TickOutcome::SkippedBusy;
    };
    let checked_at = Timestamp::now().to_string();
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

    let Some(stem) = remote.stem.as_deref() else {
        tracker.record_up_to_date(checked_at, remote);
        return TickOutcome::UpToDate;
    };

    let local = read_local_solo_state(data_dir, stem);
    let last_synced = tracker.last_synced_probe();
    match decide_solo_sync(&remote, &local, last_synced.as_ref()) {
        SyncDecision::Skip(reason) => {
            tracing::debug!(?reason, stem, iteration = ?remote.iteration, "auto solo sync skipped");
            tracker.record_up_to_date(checked_at, remote);
            TickOutcome::UpToDate
        }
        SyncDecision::Sync(reason) => {
            tracing::info!(?reason, stem, iteration = ?remote.iteration, "auto solo sync starting");
            tracker.set_state(AutoSyncState::Syncing);
            match sync_fn(guard).await {
                Ok(synced_at) => {
                    tracing::info!(stem, iteration = ?remote.iteration, "auto solo sync complete");
                    tracker.record_auto_sync_success(synced_at, remote);
                    TickOutcome::Synced
                }
                Err(err) => {
                    let fails =
                        tracker.record_failure(AutoSyncState::Error, checked_at, err.clone());
                    if fails == 1 {
                        tracing::warn!(error = %err, stem, "auto solo sync transfer failed; backing off");
                    } else {
                        tracing::debug!(error = %err, fails, stem, "auto solo sync transfer retry failed");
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
                    || run_cosmo_probe(&probe_host, probe_timeout),
                    |guard| async move {
                        let res = sync_solo_from_cosmo(&tick_cfg, guard)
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
