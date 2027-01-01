//! Offline exploratory shadow benchmark comparing existing/proxy Multi & Solo acquisition
//! selectors against the unified Bayesian sequential acquisition kernel
//! (`lablife_lab::surrogate::unified_acq`).
//!
//! Strictly read-only on SQLite snapshots inside explicit read transactions; never touches
//! live trainers, GPUs, or production explorer state.
#![forbid(unsafe_code)]

mod metrics;
mod multi_bench;
mod multi_data;
mod multi_proxy;
mod solo_bench;
mod solo_controls;
mod solo_data;

use anyhow::Result;
use clap::Parser;
use lablife_store::io::resolve_default_data_dir;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "shadow_acq_bench")]
struct Cli {
    /// Read-only path to live Solo SQLite DB (`solo-bayes-wave65.sqlite`).
    #[arg(long)]
    solo_db: Option<PathBuf>,
    /// Read-only path to live Multi SQLite DB (`mp-sweep.sqlite`).
    #[arg(long)]
    mp_db: Option<PathBuf>,
    /// Replicates for Solo Suite 1 (complete-pair replay).
    #[arg(long, default_value_t = 12)]
    solo_reps: usize,
    /// Independent environments per regime for Solo Suite 2 (3 regimes total).
    #[arg(long, default_value_t = 10)]
    solo_envs: usize,
    /// Independent environments per correlation value for Multi Suite 3 (3 correlations total).
    #[arg(long, default_value_t = 8)]
    mp_envs: usize,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let data_dir = resolve_default_data_dir();
    let solo_db = cli
        .solo_db
        .unwrap_or_else(|| data_dir.join("solo-bayes-wave65.sqlite"));
    let mp_db = cli
        .mp_db
        .unwrap_or_else(|| data_dir.join("mp-sweep.sqlite"));

    println!("# Unified Bayesian Acquisition Exploratory Shadow Benchmark");
    println!(
        "- Primary endpoint: Common-horizon AUC of Recommended Feasible HV vs. evaluation cost"
    );
    println!(
        "- Paired environmental CRN streams, fixed disjoint holdout sets, read-only SQLite transactions"
    );

    if solo_db.exists() {
        solo_bench::run_solo_suite_1_complete_pairs(&solo_db, cli.solo_reps).await?;
    } else {
        println!("\n[Solo Suite 1] Skipped: {} not found", solo_db.display());
    }

    solo_bench::run_solo_suite_2_multi_env(cli.solo_envs)?;

    if mp_db.exists() {
        multi_bench::run_multi_suite_3(&mp_db, cli.mp_envs).await?;
    } else {
        println!("\n[Multi Suite 3] Skipped: {} not found", mp_db.display());
    }

    Ok(())
}
