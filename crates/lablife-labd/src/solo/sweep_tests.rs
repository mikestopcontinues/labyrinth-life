//! Unit & regression tests for atomic byte-verified SSH push commands and detached
//! process-group teardown on caller future drop.

use super::{build_remote_push_cmd, run_script_supervised};
use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

async fn run_push_cmd(dir: &Path, expected_len: usize, stdin_bytes: &[u8]) -> TestResult {
    let script = build_remote_push_cmd(expected_len);
    let mut child = Command::new("sh")
        .args(["-c", &script])
        .env("COSMO_SOLO_DATA_DIR", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(stdin_bytes).await?;
        stdin.shutdown().await?;
    }
    let output = child.wait_with_output().await?;
    if !output.status.success() {
        return Err(format!(
            "exit {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

fn leftover_temp_files(dir: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with(".solo-sweep-config.json.tmp.") {
            out.push(name);
        }
    }
    Ok(out)
}

#[tokio::test]
async fn remote_push_cmd_enforces_exact_byte_count_and_cleans_up_temp_files() -> TestResult {
    let tmp = tempdir()?;
    let target = tmp.path().join("solo-sweep-config.json");
    let initial = br#"{"schemaVersion":1,"keep":"original"}"#;
    fs::write(&target, initial)?;

    // (a) Exact byte count replaces target atomically and leaves no temp file.
    let updated = br#"{"schemaVersion":1,"enabledModes":["shadow-hunt"]}"#;
    run_push_cmd(tmp.path(), updated.len(), updated).await?;
    assert_eq!(fs::read(&target)?, updated);
    assert_eq!(leftover_temp_files(tmp.path())?, Vec::<String>::new());

    // (b) Zero-byte stdin fails non-zero, leaves no temp file, and preserves live file.
    let zero_res = run_push_cmd(tmp.path(), updated.len(), b"").await;
    assert!(zero_res.is_err(), "0-byte stdin must fail non-zero");
    assert_eq!(fs::read(&target)?, updated);
    assert_eq!(leftover_temp_files(tmp.path())?, Vec::<String>::new());

    // (c) Truncated non-empty stdin fails non-zero, leaves no temp file, and preserves live file.
    let truncated = &updated[..updated.len() - 6];
    let trunc_res = run_push_cmd(tmp.path(), updated.len(), truncated).await;
    assert!(trunc_res.is_err(), "truncated stdin must fail non-zero");
    assert_eq!(fs::read(&target)?, updated);
    assert_eq!(leftover_temp_files(tmp.path())?, Vec::<String>::new());
    Ok(())
}

#[cfg(unix)]
async fn wait_for_pid_file(pid_file: &Path) -> Result<u32, Box<dyn Error>> {
    for _ in 0..200 {
        if let Ok(raw) = fs::read_to_string(pid_file)
            && let Ok(pid) = raw.trim().parse::<u32>()
        {
            return Ok(pid);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Err("timed out waiting for grandchild pid file".into())
}

#[cfg(unix)]
async fn is_process_alive(pid: u32) -> bool {
    let Ok(out) = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "stat="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let stat = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    !stat.is_empty() && !stat.starts_with('Z')
}

#[cfg(unix)]
#[tokio::test]
async fn dropping_supervised_sync_kills_descendants_before_releasing_lock() -> TestResult {
    let tmp = tempdir()?;
    let pid_file = tmp.path().join("grandchild.pid");
    let script_path = tmp.path().join("spawn_grandchild.sh");
    fs::write(
        &script_path,
        format!(
            "#!/bin/sh\nsleep 30 &\necho $! > \"{}\"\nwait\n",
            pid_file.display()
        ),
    )?;

    let lock = Arc::new(tokio::sync::Mutex::new(()));
    let guard = Arc::clone(&lock).lock_owned().await;
    let mut cmd = Command::new("sh");
    cmd.arg(&script_path);

    let mut fut = Box::pin(run_script_supervised(cmd, Duration::from_secs(30), guard));
    let child_pid = tokio::select! {
        res = &mut fut => {
            return Err(format!("expected supervised script to keep running, got {res:?}").into());
        }
        pid = wait_for_pid_file(&pid_file) => pid?,
    };
    assert!(
        is_process_alive(child_pid).await,
        "grandchild should be live before drop"
    );

    // Simulate HTTP client disconnect by dropping the future mid-execution.
    drop(fut);

    // Acquiring the mutex proves the detached supervisor finished group teardown & wait.
    let reacquired = tokio::time::timeout(Duration::from_secs(5), lock.lock()).await;
    assert!(
        reacquired.is_ok(),
        "supervisor must release solo_sync_lock after teardown"
    );
    drop(reacquired);

    let mut dead = false;
    for _ in 0..50 {
        if !is_process_alive(child_pid).await {
            dead = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        dead,
        "descendant pid {child_pid} still alive after supervised drop"
    );
    Ok(())
}
