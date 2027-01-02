//! Hot-reloadable `solo-sweep-config.json` state, file fingerprinting, and idle-wait helpers
//! for `lablife-solo-az bayes-explore`.

use anyhow::{Context, Result};
use lablife_lab::surrogate::{
    MultiModeActiveMask, MultiModeFactorSpace, MultiModeSamplerConfig, MultiModeSweepConfig,
};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

/// Default filename for the hot-reloadable solo sweep configuration sidecar.
pub const SOLO_SWEEP_CONFIG_FILENAME: &str = "solo-sweep-config.json";

/// Resolves the default `solo-sweep-config.json` path next to `--db`.
#[must_use]
pub fn sweep_config_path_for_db(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(
            || PathBuf::from(SOLO_SWEEP_CONFIG_FILENAME),
            |p| p.join(SOLO_SWEEP_CONFIG_FILENAME),
        )
}

/// Lightweight file metadata fingerprint detecting edits, truncations, and atomic renames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFingerprint {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

impl FileFingerprint {
    fn from_path(path: &Path) -> std::io::Result<Option<Self>> {
        match std::fs::metadata(path) {
            Ok(meta) => Ok(Some(Self::from_metadata(&meta))),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    fn from_metadata(meta: &std::fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            len: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            dev: meta.dev(),
            #[cfg(unix)]
            ino: meta.ino(),
        }
    }
}

/// Live hot-reload state retained across adaptive batches so corrupt or invalid edits never crash
/// a running continuous explorer.
#[derive(Debug, Clone)]
pub struct SweepReloadState {
    pub path: PathBuf,
    cli_sampler: MultiModeSamplerConfig,
    pub active_mask: Option<MultiModeActiveMask>,
    pub sampler: MultiModeSamplerConfig,
    pub max_cell_games: Option<u32>,
    pub config_updated_at: Option<String>,
    pub warning: Option<String>,
    last_fingerprint: Option<FileFingerprint>,
}

impl SweepReloadState {
    #[must_use]
    pub fn new(path: PathBuf, cli_sampler: MultiModeSamplerConfig) -> Self {
        Self {
            path,
            cli_sampler,
            active_mask: None,
            sampler: cli_sampler,
            max_cell_games: None,
            config_updated_at: None,
            warning: None,
            last_fingerprint: None,
        }
    }

    /// Resolves the active cell-depth cap from hot-reloaded `maxCellGames` (wire convention:
    /// `Some(0)` = uncapped `u32::MAX`, `Some(n)` = clamped `>= promote_games`, `None` = CLI cap).
    #[must_use]
    pub fn effective_max_cell_games(&self, cli_max: u32, promote_games: u32) -> u32 {
        match self.max_cell_games {
            Some(0) => u32::MAX,
            Some(n) => n.max(promote_games),
            None => cli_max,
        }
    }

    /// Converts an effective depth cap back to status-JSON wire form (`0` when uncapped).
    #[must_use]
    pub const fn wire_max_cell_games(effective: u32) -> u32 {
        if effective == u32::MAX { 0 } else { effective }
    }

    /// Fails closed at process startup if an existing `solo-sweep-config.json` failed parse or
    /// validation (preventing silent fallback to the unmasked full grid over disabled modes).
    pub fn ensure_valid_initial_load(&self) -> Result<()> {
        if let Some(ref msg) = self.warning {
            anyhow::bail!(
                "refusing to start bayes-explore with invalid sweep config {}: {msg} — fix or remove the file before restarting",
                self.path.display()
            );
        }
        Ok(())
    }

    /// Re-reads and validates `self.path` cleanly at the start of every adaptive batch.
    ///
    /// - Missing file -> unmasked full space using CLI sampler defaults, warning cleared.
    /// - Valid JSON + valid compiled mask -> updates active mask, sampler, and `updated_at`.
    /// - Corrupt JSON, I/O error, or invalid mask -> logs warning, retains last known good mask
    ///   (or unmasked if none yet), and records `self.warning` for status reporting.
    pub fn reload(&mut self, space: &MultiModeFactorSpace) {
        let meta = match std::fs::metadata(&self.path) {
            Ok(m) => m,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                if self.active_mask.is_some() || self.warning.is_some() {
                    tracing::info!(
                        path = %self.path.display(),
                        "Sweep config removed; reverting to full unmasked space and CLI defaults"
                    );
                }
                self.active_mask = None;
                self.sampler = self.cli_sampler;
                self.max_cell_games = None;
                self.config_updated_at = None;
                self.warning = None;
                self.last_fingerprint = None;
                return;
            }
            Err(err) => {
                let msg = format!("failed to stat {}: {err}", self.path.display());
                tracing::warn!(path = %self.path.display(), error = %err, "Sweep config reload failed; retaining previous state");
                self.warning = Some(msg);
                self.last_fingerprint = None;
                return;
            }
        };

        let fp = FileFingerprint::from_metadata(&meta);
        match load_and_compile(&self.path, space) {
            Ok((cfg, mask)) => {
                let changed = self.active_mask.as_ref() != Some(&mask)
                    || self.sampler != cfg.sampler
                    || self.max_cell_games != cfg.max_cell_games
                    || self.config_updated_at.as_deref() != Some(cfg.updated_at.as_str())
                    || self.warning.is_some();
                if changed {
                    tracing::info!(
                        path = %self.path.display(),
                        updated_at = %cfg.updated_at,
                        updated_by = %cfg.updated_by,
                        active_cells = mask.active_cell_count(),
                        enabled_modes = ?mask.enabled_mode_ids(),
                        screen_budget = cfg.sampler.screen_budget,
                        promote_budget = cfg.sampler.promote_budget,
                        min_per_mode_screen = cfg.sampler.min_per_mode_screen,
                        frontier_alpha = cfg.sampler.frontier_alpha,
                        max_cell_games = ?cfg.max_cell_games,
                        "Reloaded solo sweep config"
                    );
                }
                self.active_mask = Some(mask);
                self.sampler = cfg.sampler;
                self.max_cell_games = cfg.max_cell_games;
                self.config_updated_at = Some(cfg.updated_at);
                self.warning = None;
                self.last_fingerprint = Some(fp);
            }
            Err(err) => {
                let msg = format!("{err:#}");
                tracing::warn!(
                    path = %self.path.display(),
                    error = %msg,
                    "Invalid solo sweep config; retaining last known good mask"
                );
                self.warning = Some(msg);
                self.last_fingerprint = Some(fp);
            }
        }
    }

    /// Blocks in `poll_interval` ticks (checking `stop_flag` every 250 ms) until either
    /// `stop_flag` is set (`false`) or `self.path`'s metadata fingerprint changes (`true`).
    pub fn wait_for_change_or_stop(&self, stop_flag: &AtomicBool, poll_interval: Duration) -> bool {
        let sub_step = Duration::from_millis(250).min(poll_interval);
        while !stop_flag.load(Ordering::SeqCst) {
            let mut waited = Duration::ZERO;
            while waited < poll_interval {
                if stop_flag.load(Ordering::SeqCst) {
                    return false;
                }
                let sleep_for = sub_step.min(poll_interval.saturating_sub(waited));
                std::thread::sleep(sleep_for);
                waited += sleep_for;
            }
            match FileFingerprint::from_path(&self.path) {
                Ok(current) if current != self.last_fingerprint => {
                    tracing::info!(
                        path = %self.path.display(),
                        "Detected sweep config metadata change while idle; waking to reload"
                    );
                    return true;
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(
                        path = %self.path.display(),
                        error = %err,
                        "Failed to stat sweep config while idle; waking to re-check"
                    );
                    return true;
                }
            }
        }
        false
    }
}

fn load_and_compile(
    path: &Path,
    space: &MultiModeFactorSpace,
) -> Result<(MultiModeSweepConfig, MultiModeActiveMask)> {
    let raw = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let cfg: MultiModeSweepConfig =
        serde_json::from_str(&raw).with_context(|| format!("parse JSON in {}", path.display()))?;
    if cfg.schema_version != 1 {
        anyhow::bail!(
            "unsupported solo sweep config schemaVersion {} in {} (expected 1)",
            cfg.schema_version,
            path.display()
        );
    }
    let mask = space
        .compile_active_mask(&cfg)
        .with_context(|| format!("compile active mask from {}", path.display()))?;
    Ok((cfg, mask))
}
