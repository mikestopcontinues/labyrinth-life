//! Unit & integration tests for automatic background Cosmo -> Mac Solo sync change detection,
//! lock serialization, offline backoff, and `ShutdownGuard` cancellation.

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

    let none_probe = parse_remote_probe("stem=none\n");
    assert_eq!(
        none_probe,
        Some(mk_probe(None, None, None, None, None, None, None))
    );

    assert_eq!(parse_remote_probe("garbage output"), None);
}

#[test]
fn decide_solo_sync_skips_when_unchanged_and_triggers_on_advances_or_wal_changes() {
    let matching_local = LocalSoloState {
        db_exists_nonempty: true,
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

    // No remote DB -> skip cleanly.
    let empty_remote = mk_probe(None, None, None, None, None, None, None);
    assert_eq!(
        decide_solo_sync(&empty_remote, &matching_local, None),
        SyncDecision::Skip(SkipReason::NoRemoteDb)
    );

    // Local DB missing -> trigger even when status matches.
    let missing_db = LocalSoloState {
        db_exists_nonempty: false,
        ..matching_local.clone()
    };
    assert_eq!(
        decide_solo_sync(&remote, &missing_db, None),
        SyncDecision::Sync(SyncReason::LocalDbMissing)
    );

    // Cold start matching status -> skip (0 bytes transferred).
    assert_eq!(
        decide_solo_sync(&remote, &matching_local, None),
        SyncDecision::Skip(SkipReason::UpToDate)
    );

    // Cold start missing local status -> trigger.
    let no_status = LocalSoloState {
        db_exists_nonempty: true,
        iteration: None,
        updated_at: None,
        state: None,
    };
    assert_eq!(
        decide_solo_sync(&remote, &no_status, None),
        SyncDecision::Sync(SyncReason::LocalStatusMissing)
    );

    // Newer remote iteration or updatedAt -> trigger.
    let newer_iter = mk_probe(
        Some("solo-bayes-wave65"),
        Some("100:10"),
        Some("20:10"),
        Some("50:10"),
        Some(1163),
        Some("2027-01-01T23:06:08Z"),
        Some("running"),
    );
    assert_eq!(
        decide_solo_sync(&newer_iter, &matching_local, None),
        SyncDecision::Sync(SyncReason::StatusChanged)
    );

    let newer_ts = mk_probe(
        Some("solo-bayes-wave65"),
        Some("100:10"),
        Some("20:10"),
        Some("50:10"),
        Some(1162),
        Some("2027-01-02T00:00:00Z"),
        Some("idle"),
    );
    assert_eq!(
        decide_solo_sync(&newer_ts, &matching_local, None),
        SyncDecision::Sync(SyncReason::StatusChanged)
    );

    // Warm session: same status & db/wal -> skip; mid-batch WAL commit -> trigger!
    assert_eq!(
        decide_solo_sync(&remote, &matching_local, Some(&remote)),
        SyncDecision::Skip(SkipReason::UpToDate)
    );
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
        decide_solo_sync(&wal_advanced, &matching_local, Some(&remote)),
        SyncDecision::Sync(SyncReason::RemoteDbOrWalChanged)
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
async fn run_auto_sync_tick_serializes_lock_skips_unchanged_and_recovers_from_offline() -> TestResult
{
    let tmp = tempdir()?;
    let data = tmp.path();
    std::fs::write(data.join("solo-bayes-wave65.sqlite"), b"sqlite-placeholder")?;
    std::fs::write(
        data.join("solo-bayes-wave65-status.json"),
        r#"{"iteration":10,"updatedAt":"2027-01-01T12:00:00Z","state":"idle"}"#,
    )?;

    let lock = Arc::new(tokio::sync::Mutex::new(()));
    let tracker = AutoSoloSyncTracker::new(true, 60);
    let sync_calls = Arc::new(AtomicUsize::new(0));

    // 1. Holding solo_sync_lock causes tick to skip cleanly without calling probe or sync.
    let manual_guard = Arc::clone(&lock).lock_owned().await;
    let probe_calls = Arc::new(AtomicUsize::new(0));
    let pc = Arc::clone(&probe_calls);
    let sc = Arc::clone(&sync_calls);
    let busy = run_auto_sync_tick(
        data,
        &lock,
        &tracker,
        || async move {
            pc.fetch_add(1, Ordering::SeqCst);
            Ok(mk_probe(None, None, None, None, None, None, None))
        },
        |_g| async move {
            sc.fetch_add(1, Ordering::SeqCst);
            Ok("2027-01-01T12:01:00Z".to_owned())
        },
    )
    .await;
    assert_eq!(busy, TickOutcome::SkippedBusy);
    assert_eq!(probe_calls.load(Ordering::SeqCst), 0);
    assert_eq!(sync_calls.load(Ordering::SeqCst), 0);
    drop(manual_guard);

    // 2. Same remote status -> UpToDate, 0 sync transfers.
    let same_probe = mk_probe(
        Some("solo-bayes-wave65"),
        Some("18:1"),
        None,
        Some("70:1"),
        Some(10),
        Some("2027-01-01T12:00:00Z"),
        Some("idle"),
    );
    let sc = Arc::clone(&sync_calls);
    let p1 = same_probe.clone();
    let res1 = run_auto_sync_tick(
        data,
        &lock,
        &tracker,
        || async move { Ok(p1) },
        |_g| async move {
            sc.fetch_add(1, Ordering::SeqCst);
            Ok("2027-01-01T12:01:00Z".to_owned())
        },
    )
    .await;
    assert_eq!(res1, TickOutcome::UpToDate);
    assert_eq!(sync_calls.load(Ordering::SeqCst), 0);
    assert_eq!(tracker.snapshot().state, AutoSyncState::UpToDate);
    assert_eq!(tracker.snapshot().last_remote_iteration, Some(10));

    // 3. Cosmo offline -> Offline outcome with failure count 1, then 2.
    let off1 = run_auto_sync_tick(
        data,
        &lock,
        &tracker,
        || async { Err("connection timed out".to_owned()) },
        |_g| async { Ok(String::new()) },
    )
    .await;
    assert_eq!(
        off1,
        TickOutcome::Offline {
            consecutive_failures: 1
        }
    );
    assert_eq!(tracker.snapshot().state, AutoSyncState::Offline);
    assert_eq!(
        tracker.snapshot().last_error.as_deref(),
        Some("connection timed out")
    );

    // 4. Remote advances -> triggers sync, resets error/backoff, updates last_synced_at.
    let advanced = mk_probe(
        Some("solo-bayes-wave65"),
        Some("18:2"),
        Some("4096:2"),
        Some("70:2"),
        Some(11),
        Some("2027-01-01T12:05:00Z"),
        Some("running"),
    );
    let sc = Arc::clone(&sync_calls);
    let res_sync = run_auto_sync_tick(
        data,
        &lock,
        &tracker,
        || async move { Ok(advanced) },
        |_g| async move {
            sc.fetch_add(1, Ordering::SeqCst);
            Ok("2027-01-01T12:05:02Z".to_owned())
        },
    )
    .await;
    assert_eq!(res_sync, TickOutcome::Synced);
    assert_eq!(sync_calls.load(Ordering::SeqCst), 1);
    let snap = tracker.snapshot();
    assert_eq!(snap.state, AutoSyncState::Synced);
    assert_eq!(snap.last_synced_at.as_deref(), Some("2027-01-01T12:05:02Z"));
    assert_eq!(snap.last_remote_iteration, Some(11));
    assert_eq!(snap.last_error, None);
    Ok(())
}

#[tokio::test]
async fn spawn_auto_solo_sync_stops_cleanly_on_shutdown_guard() -> TestResult {
    let tmp = tempdir()?;
    let cfg = LabdConfig {
        data_dir: tmp.path().to_path_buf(),
        audience_dir: tmp.path().join("audience"),
        solo_dir: tmp.path().to_path_buf(),
        repo_root: tmp.path().to_path_buf(),
        static_dir: None,
        solo_cosmo_host: Some("cosmo".to_owned()),
    };
    let stop_flag = Arc::new(AtomicBool::new(false));
    let shutdown = ShutdownGuard::from_flag(Arc::clone(&stop_flag))?;
    let lock = Arc::new(tokio::sync::Mutex::new(()));
    let tracker = Arc::new(AutoSoloSyncTracker::new(true, 60));

    let handle = spawn_auto_solo_sync(
        cfg,
        lock,
        tracker,
        shutdown.clone(),
        AutoSyncConfig {
            initial_delay: Duration::from_secs(30),
            ..AutoSyncConfig::default()
        },
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    shutdown.trigger();
    let joined = tokio::time::timeout(Duration::from_secs(2), handle).await;
    assert!(
        joined.is_ok(),
        "auto-sync task must exit promptly on shutdown"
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

    // Empty directory -> stem=none
    let empty = run_probe().await?;
    assert_eq!(empty.and_then(|p| p.stem), None);

    // Wave-65 DB + status JSON + decoy -shm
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
    assert_eq!(p1.updated_at.as_deref(), Some("2027-01-01T23:06:08Z"));
    assert_eq!(p1.state.as_deref(), Some("idle"));

    // Touching/growing -shm MUST NOT change probe equality
    std::fs::write(
        tmp.path().join("solo-bayes-wave65.sqlite-shm"),
        b"shm-different-bytes",
    )?;
    let p2 = run_probe().await?.ok_or("expected parsed probe")?;
    assert_eq!(p1, p2);
    Ok(())
}
