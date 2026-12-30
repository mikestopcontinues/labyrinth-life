#![forbid(unsafe_code)]

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=LABLIFE_GIT_SHA");
    println!("cargo:rerun-if-env-changed=LABLIFE_GIT_DIRTY");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/packed-refs");

    let git_sha = std::env::var("LABLIFE_GIT_SHA")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "unknown".to_owned());

    let git_dirty = std::env::var("LABLIFE_GIT_DIRTY")
        .ok()
        .map(|s| matches!(s.trim(), "1" | "true" | "TRUE" | "yes"))
        .or_else(|| {
            Command::new("git")
                .args(["status", "--porcelain"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| !o.stdout.is_empty())
        })
        .unwrap_or(false);

    println!("cargo:rustc-env=LABLIFE_BUILD_GIT_SHA={git_sha}");
    println!("cargo:rustc-env=LABLIFE_BUILD_GIT_DIRTY={git_dirty}");
}
