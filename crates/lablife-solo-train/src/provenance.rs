//! Exact git-revision and SHA-256 provenance capture for `lablife-solo-az` runs (works both inside
//! live Git checkouts and inside `git archive` source builds when `LABLIFE_GIT_SHA` is supplied).

use anyhow::Result;
use lablife_store::io::RunMetadata;
use std::path::Path;
use std::process::Command;

const BUILD_GIT_SHA: &str = env!("LABLIFE_BUILD_GIT_SHA");
const BUILD_GIT_DIRTY: &str = env!("LABLIFE_BUILD_GIT_DIRTY");

/// Resolves `(git_sha, git_dirty)` preferring live `git rev-parse HEAD` and falling back to the
/// compile-time `LABLIFE_BUILD_GIT_SHA` captured by `build.rs`.
#[must_use]
pub fn resolve_git_state() -> (String, bool) {
    let live_sha = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    if let Some(sha) = live_sha {
        let dirty = Command::new("git")
            .args(["status", "--porcelain"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .is_some_and(|o| !o.stdout.is_empty());
        return (sha, dirty);
    }

    let dirty = matches!(BUILD_GIT_DIRTY, "true" | "1");
    (BUILD_GIT_SHA.to_owned(), dirty)
}

/// Captures [`RunMetadata`] preserving full 40-char git SHA (never silently downgrading to
/// `"unknown"` when compile-time `LABLIFE_GIT_SHA` was embedded).
#[must_use]
pub fn capture_run_metadata_exact(
    command: impl Into<String>,
    config_payload: &str,
    parent_model_sha256: Option<String>,
    rng_seed: Option<String>,
) -> RunMetadata {
    let mut meta = RunMetadata::capture(command, config_payload, parent_model_sha256, rng_seed);
    let (sha, dirty) = resolve_git_state();
    if sha != "unknown" {
        meta.git_sha = sha;
        meta.git_dirty = dirty;
    }
    meta
}

/// Computes lowercase 64-hex SHA-256 of `path` using OS `shasum -a 256` or `sha256sum`.
pub fn compute_file_sha256(path: &Path) -> Result<String> {
    let candidates: [(&str, &[&str]); 2] = [("shasum", &["-a", "256"]), ("sha256sum", &[])];
    for (bin, args) in candidates {
        if let Ok(output) = Command::new(bin).args(args).arg(path).output()
            && output.status.success()
            && let Ok(text) = String::from_utf8(output.stdout)
            && let Some(hex) = text.split_whitespace().next()
            && hex.len() == 64
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Ok(hex.to_ascii_lowercase());
        }
    }
    anyhow::bail!(
        "failed to compute SHA-256 for {} (neither `shasum -a 256` nor `sha256sum` succeeded)",
        path.display()
    )
}
