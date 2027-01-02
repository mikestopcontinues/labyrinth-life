//! Unit & integration tests for automatic background Cosmo -> Mac Solo sync change detection,
//! persisted pre-sync probe state, WAL throttling, newer-local protection, coarse liveSync
//! fingerprinting, lock serialization, and `ShutdownGuard` cancellation.

use super::*;
use std::error::Error;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tempfile::tempdir;
use tokio::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

fn mk_probe(
    stem: Option<&str>,
    db_stat: Option<&str>,
    wal_stat: Option<&str>,
    status_stat: Option<&str>,
    iteration: Option<u64>,
    updated_at: Option<&str>,
    state: Option<&str>,
) -> RemoteSoloProbe {
    RemoteSoloProbe {
        stem: stem.map(ToOwned::to_owned),
        db_stat: db_stat.map(ToOwned::to_owned),
        wal_stat: wal_stat.map(ToOwned::to_owned),
        status_stat: status_stat.map(ToOwned::to_owned),
        iteration,
        updated_at: updated_at.map(ToOwned::to_owned),
        state: state.map(ToOwned::to_owned),
    }
}

#[test]
fn env_flag_disables_on_falsey_values_and_defaults_on() {
    assert!(is_auto_solo_sync_enabled_value(None));
    assert!(is_auto_solo_sync_enabled_value(Some("")));
    assert!(is_auto_solo_sync_enabled_value(Some("1")));
    assert!(is_auto_solo_sync_enabled_value(Some("true")));
    assert!(!is_auto_solo_sync_enabled_value(Some("0")));
    assert!(!is_auto_solo_sync_enabled_value(Some("false")));
    assert!(!is_auto_solo_sync_enabled_value(Some("OFF")));
    assert!(!is_auto_solo_sync_enabled_value(Some("no")));
}

#[test]
fn parse_remote_probe_handles_wave65_none_and_missing_status() {
    let parsed = parse_remote_probe(
        "stem=solo-bayes-wave65\n\
         db_stat=75927552:1798844768\n\
         wal_stat=missing\n\
         status_stat=5336:1798844768\n\
         iteration=1162\n\
         updated_at=2027-01-01T23:06:08Z\n\
         state=idle\n",
    );
    assert_eq!(
        parsed,
        Some(mk_probe(
            Some("solo-bayes-wave65"),
            Some("75927552:1798844768"),
            None,
            Some("5336:1798844768"),
            Some(1162),
            Some("2027-01-01T23:06:08Z"),
            Some("idle"),
        ))
    );
    assert_eq!(
        parse_remote_probe("stem=none\n"),
        Some(mk_probe(None, None, None, None, None, None, None))
    );
    assert_eq!(parse_remote_probe("garbage output"), None);
}

#[test]
fn decide_solo_sync_guards_local_newer_wal_and_throttles_mid_batch_wal_pulls() {
    let matching_local = LocalSoloState {
        db_exists_nonempty: true,
        has_nonempty_wal: false,
        iteration: Some(1162),
        updated_at: Some("2027-01-01T23:06:08Z".to_owned()),
        state: Some("idle".to_owned()),
    };
    let remote = mk_probe(
        Some("solo-bayes-wave65"),
        Some("100:10"),
        Some("20:10"),
        Some("50:10"),
        Some(1162),
        Some("2027-01-01T23:06:08Z"),
        Some("idle"),
    );

    assert_eq!(
        decide_solo_sync(
            &mk_probe(None, None, None, None, None, None, None),
            &matching_local,
            None,
            None,
            1_000,
            300
        ),
        SyncDecision::Skip(SkipReason::NoRemoteDb)
    );
    assert_eq!(
        decide_solo_sync(
            &remote,
            &LocalSoloState {
                db_exists_nonempty: false,
                ..matching_local.clone()
            },
            None,
            None,
            1_000,
            300
        ),
        SyncDecision::Sync(SyncReason::LocalDbMissing)
    );
    assert_eq!(
        decide_solo_sync(&remote, &matching_local, None, None, 1_000, 300),
        SyncDecision::Skip(SkipReason::UpToDate)
    );
    // Never downgrade a newer local DB (L2).
    let older_remote = mk_probe(
        Some("solo-bayes-wave65"),
        Some("100:10"),
        Some("20:10"),
        Some("50:10"),
        Some(1161),
        Some("2027-01-01T22:00:00Z"),
        Some("idle"),
    );
    assert_eq!(
        decide_solo_sync(
            &older_remote,
            &matching_local,
            Some(&remote),
            None,
            1_000,
            300
        ),
        SyncDecision::Skip(SkipReason::LocalNewer)
    );
    // Local uncheckpointed WAL without remote status advance -> skip (L2).
    let local_wal = LocalSoloState {
        has_nonempty_wal: true,
        ..matching_local.clone()
    };
    assert_eq!(
        decide_solo_sync(&remote, &local_wal, Some(&remote), None, 1_000, 300),
        SyncDecision::Skip(SkipReason::LocalHasUncheckpointedWal)
    );
    // WAL-only advance inside 5m cooldown -> throttled (L3); after cooldown -> sync!
    let wal_advanced = mk_probe(
        Some("solo-bayes-wave65"),
        Some("100:10"),
        Some("4096:15"),
        Some("50:10"),
        Some(1162),
        Some("2027-01-01T23:06:08Z"),
        Some("idle"),
    );
    assert_eq!(
        decide_solo_sync(
            &wal_advanced,
            &matching_local,
            Some(&remote),
            Some(900),
            1_050,
            300
        ),
        SyncDecision::Skip(SkipReason::WalPullThrottled)
    );
    assert_eq!(
        decide_solo_sync(
            &wal_advanced,
            &matching_local,
            Some(&remote),
            Some(900),
            1_201,
            300
        ),
        SyncDecision::Sync(SyncReason::RemoteDbOrWalChanged)
    );
    // Status advance ignores WAL cooldown and syncs immediately!
    let newer_iter = mk_probe(
        Some("solo-bayes-wave65"),
        Some("100:10"),
        Some("4096:15"),
        Some("60:15"),
        Some(1163),
        Some("2027-01-01T23:08:00Z"),
        Some("running"),
    );
    assert_eq!(
        decide_solo_sync(
            &newer_iter,
            &matching_local,
            Some(&remote),
            Some(1_040),
            1_050,
            300
        ),
        SyncDecision::Sync(SyncReason::StatusChanged)
    );
}

#[test]
fn compute_backoff_doubles_and_caps() {
    let base = Duration::from_secs(60);
    let cap = Duration::from_secs(300);
    assert_eq!(compute_backoff(base, cap, 0), Duration::from_secs(60));
    assert_eq!(compute_backoff(base, cap, 1), Duration::from_secs(60));
    assert_eq!(compute_backoff(base, cap, 2), Duration::from_secs(120));
    assert_eq!(compute_backoff(base, cap, 3), Duration::from_secs(240));
    assert_eq!(compute_backoff(base, cap, 4), Duration::from_secs(300));
    assert_eq!(compute_backoff(base, cap, 10), Duration::from_secs(300));
}

#[tokio::test]
async fn tick_serializes_lock_persists_pre_sync_probe_and_updates_coarse_fingerprint() -> TestResult
{
    let tmp = tempdir()?;
    let data = tmp.path();
    std::fs::write(data.join("solo-bayes-wave65.sqlite"), b"sqlite-placeholder")?;
    std::fs::write(
        data.join("solo-bayes-wave65-status.json"),
        r#"{"iteration":10,"updatedAt":"2027-01-01T12:00:00Z","state":"idle"}"#,
    )?;

    let lock = Arc::new(tokio::sync::Mutex::new(()));
    let tracker = AutoSoloSyncTracker::open_from_dir(data, true, 60);
    let fp_initial = tracker.fingerprint_part();
    assert_eq!(fp_initial, "auto-sync:online:none");
    let sync_calls = Arc::new(AtomicUsize::new(0));

    // Busy lock skips cleanly without probing or syncing.
    let manual_guard = Arc::clone(&lock).lock_owned().await;
    let sc = Arc::clone(&sync_calls);
    assert_eq!(
        run_auto_sync_tick(
            data,
            &lock,
            &tracker,
            300,
            || async { Ok(mk_probe(None, None, None, None, None, None, None)) },
            |_stem, _g| async move {
                sc.fetch_add(1, Ordering::SeqCst);
                Ok("t".to_owned())
            },
        )
        .await,
        TickOutcome::SkippedBusy
    );
    drop(manual_guard);

    // Offline changes coarse fingerprint; repeated up-to-date polls keep it stable (M3).
    assert_eq!(
        run_auto_sync_tick(
            data,
            &lock,
            &tracker,
            300,
            || async { Err("ssh timeout".to_owned()) },
            |_stem, _g| async { Ok(String::new()) },
        )
        .await,
        TickOutcome::Offline {
            consecutive_failures: 1
        }
    );
    assert_eq!(tracker.fingerprint_part(), "auto-sync:offline:none");

    // Status advance syncs and persists pre-sync probe sidecar to survive restart (M4).
    let pre_sync = mk_probe(
        Some("solo-bayes-wave65"),
        Some("18:2"),
        Some("4096:2"),
        Some("70:2"),
        Some(11),
        Some("2027-01-01T12:05:00Z"),
        Some("running"),
    );
    let pre_clone = pre_sync.clone();
    let sc = Arc::clone(&sync_calls);
    assert_eq!(
        run_auto_sync_tick(
            data,
            &lock,
            &tracker,
            300,
            || async move { Ok(pre_clone) },
            |stem, _g| async move {
                assert_eq!(stem, "solo-bayes-wave65");
                sc.fetch_add(1, Ordering::SeqCst);
                Ok("2027-01-01T12:05:02Z".to_owned())
            },
        )
        .await,
        TickOutcome::Synced
    );
    assert_eq!(sync_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        tracker.fingerprint_part(),
        "auto-sync:online:2027-01-01T12:05:02Z"
    );

    // Reloading tracker from disk preserves pre-sync probe so a newer mid-batch WAL triggers sync!
    let reloaded = AutoSoloSyncTracker::open_from_dir(data, true, 60);
    assert_eq!(reloaded.last_synced_probe(), Some(pre_sync));
    assert_eq!(
        reloaded.snapshot().last_synced_at.as_deref(),
        Some("2027-01-01T12:05:02Z")
    );
    Ok(())
}

#[tokio::test]
async fn shutdown_stops_auto_sync_cleanly_and_waits_for_in_flight_lock() -> TestResult {
    let tmp = tempdir()?;
    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: Some("cosmo".to_owned()),
    };
    let shutdown = ShutdownGuard::from_flag(Arc::new(AtomicBool::new(false)))?;
    let lock = Arc::new(tokio::sync::Mutex::new(()));
    let tracker = Arc::new(AutoSoloSyncTracker::new(true, 60));

    let handle = spawn_auto_solo_sync(
        cfg,
        Arc::clone(&lock),
        tracker,
        shutdown.clone(),
        AutoSyncConfig {
            initial_delay: Duration::from_secs(30),
            ..AutoSyncConfig::default()
        },
    );
    let released = Arc::new(AtomicBool::new(false));
    let released_bg = Arc::clone(&released);
    let guard = Arc::clone(&lock).lock_owned().await;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(80)).await;
        released_bg.store(true, Ordering::SeqCst);
        drop(guard);
    });

    shutdown.trigger();
    assert!(
        tokio::time::timeout(Duration::from_secs(2), handle)
            .await
            .is_ok()
    );
    let _waited = tokio::time::timeout(Duration::from_secs(2), lock.lock()).await?;
    assert!(
        released.load(Ordering::SeqCst),
        "shutdown lock wait must wait until in-flight sync releases lock"
    );
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn remote_probe_cmd_executes_cleanly_and_excludes_shm() -> TestResult {
    let tmp = tempdir()?;
    let run_probe = || async {
        let out = Command::new("sh")
            .args(["-c", build_remote_probe_cmd()])
            .env("COSMO_SOLO_DATA_DIR", tmp.path())
            .output()
            .await?;
        assert!(
            out.status.success(),
            "probe failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok::<_, Box<dyn Error>>(parse_remote_probe(&String::from_utf8_lossy(&out.stdout)))
    };

    assert_eq!(run_probe().await?.and_then(|p| p.stem), None);
    std::fs::write(tmp.path().join("solo-bayes-wave6.sqlite"), b"old")?;
    std::fs::write(tmp.path().join("solo-bayes-wave65.sqlite"), b"new-db-bytes")?;
    std::fs::write(tmp.path().join("solo-bayes-wave65.sqlite-shm"), b"shm-1")?;
    std::fs::write(
        tmp.path().join("solo-bayes-wave65-status.json"),
        r#"{"iteration":1162,"updatedAt":"2027-01-01T23:06:08Z","state":"idle"}"#,
    )?;
    let p1 = run_probe().await?.ok_or("expected parsed probe")?;
    assert_eq!(p1.stem.as_deref(), Some("solo-bayes-wave65"));
    assert_eq!(p1.iteration, Some(1162));
    std::fs::write(
        tmp.path().join("solo-bayes-wave65.sqlite-shm"),
        b"shm-different-bytes",
    )?;
    assert_eq!(p1, run_probe().await?.ok_or("expected parsed probe")?);
    Ok(())
}

#[tokio::test]
async fn checking_preserves_settled_health_and_disabled_manual_sync_stays_disabled() -> TestResult {
    let tmp = tempdir()?;
    let data = tmp.path();
    let lock = Arc::new(tokio::sync::Mutex::new(()));
    let tracker = AutoSoloSyncTracker::new(true, 60);

    // Move to offline.
    assert_eq!(
        run_auto_sync_tick(
            data,
            &lock,
            &tracker,
            300,
            || async { Err("offline".to_owned()) },
            |_stem, _g| async { Ok(String::new()) },
        )
        .await,
        TickOutcome::Offline {
            consecutive_failures: 1
        }
    );
    assert_eq!(tracker.fingerprint_part(), "auto-sync:offline:none");

    // During `Checking` on a failing retry, fingerprint MUST stay `offline` (no flap).
    let during_fail = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let cap_fail = Arc::clone(&during_fail);
    let _ = run_auto_sync_tick(
        data,
        &lock,
        &tracker,
        300,
        || {
            if let Ok(mut slot) = cap_fail.lock() {
                *slot = tracker.fingerprint_part();
            }
            async { Err("still offline".to_owned()) }
        },
        |_stem, _g| async { Ok(String::new()) },
    )
    .await;
    assert_eq!(
        during_fail.lock().ok().as_deref().map(String::as_str),
        Some("auto-sync:offline:none")
    );
    assert_eq!(tracker.fingerprint_part(), "auto-sync:offline:none");

    // During `Checking` on recovery, stays `offline` mid-probe then transitions cleanly to `online`.
    let during_ok = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let cap_ok = Arc::clone(&during_ok);
    assert_eq!(
        run_auto_sync_tick(
            data,
            &lock,
            &tracker,
            300,
            || {
                if let Ok(mut slot) = cap_ok.lock() {
                    *slot = tracker.fingerprint_part();
                }
                async { Ok(mk_probe(None, None, None, None, None, None, None)) }
            },
            |_stem, _g| async { Ok(String::new()) },
        )
        .await,
        TickOutcome::UpToDate
    );
    assert_eq!(
        during_ok.lock().ok().as_deref().map(String::as_str),
        Some("auto-sync:offline:none")
    );
    assert_eq!(tracker.fingerprint_part(), "auto-sync:online:none");

    // Manual sync while auto-sync is disabled preserves `AutoSyncState::Disabled`.
    let disabled = AutoSoloSyncTracker::new(false, 60);
    disabled.record_manual_sync_success(data, "2027-01-02T14:00:00Z".to_owned(), None);
    assert_eq!(disabled.snapshot().state, AutoSyncState::Disabled);
    assert_eq!(
        disabled.fingerprint_part(),
        "auto-sync:disabled:2027-01-02T14:00:00Z"
    );
    Ok(())
}
