#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

mod cmd_diagnose;
mod cmd_eval_nn;
mod cmd_sweep;
mod matrix;
#[cfg(feature = "metal-train")]
mod nn_model;
mod selfplay;
mod store;
#[cfg(feature = "metal-train")]
mod trainer;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lablife_lab::atomic_io::atomic_write_bytes;
use lablife_lab::provenance::{init_tracing, spawn_shutdown_signal_listener};
use lablife_solo_ai::SoloFastNet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

type SummaryRow = (String, String, f64, f64, f64, f64, f64, Option<f64>);

async fn load_summary_rows(pool: &sqlx::SqlitePool) -> Result<Vec<SummaryRow>> {
    let rows: Vec<SummaryRow> = sqlx::query_as(
        "SELECT c.archetype, c.label, s.total, s.sk, s.dr, s.tn, s.ae,
                (SELECT win_rate FROM solo_evaluations e
                 WHERE e.run_id = s.run_id AND e.config_id = s.config_id AND e.agent_tier = 'clb32'
                 LIMIT 1)
         FROM solo_scores s
         JOIN solo_configs c ON c.config_id = s.config_id
         ORDER BY s.total DESC
         LIMIT 25",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Resolves the canonical data directory from `LABLIFE_DATA_DIR`, `LLLAB_DATA_DIR`,
/// or `$HOME/.local/share/lablife` (matching `lablife-labd`).
fn resolve_default_data_dir() -> PathBuf {
    for key in ["LABLIFE_DATA_DIR", "LLLAB_DATA_DIR"] {
        if let Ok(val) = std::env::var(key)
            && !val.trim().is_empty()
        {
            return PathBuf::from(val.trim());
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(home).join(".local/share/lablife")
}

fn default_solo_db(filename: &str) -> PathBuf {
    resolve_default_data_dir().join(filename)
}

#[derive(Parser)]
#[command(
    name = "lablife-solo-az",
    about = "1P Solo Labyrinth Life sweep & telemetry CLI"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a calibrated Wave-5 / Wave-5.5 / Wave-5-final solo sweep + 120-card paired CRN ablations.
    Sweep {
        /// Target SQLite DB path (defaults to `~/.local/share/lablife/solo-wave5.sqlite`).
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long, default_value_t = 10)]
        threads: usize,
        #[arg(long, default_value_t = 64)]
        games_per_tier: u32,
        #[arg(long, action = clap::ArgAction::Set, default_value_t = true)]
        include_exp128: bool,
        #[arg(long, action = clap::ArgAction::Set, default_value_t = true)]
        include_oracle128: bool,
        #[arg(long, default_value = "wave5")]
        run_prefix: String,
        /// Matrix selector: `wave5` (21-cell), `wave55` (7-cell centering), or `wave5-final` (16-cell solo-v7 finalists/ladders).
        #[arg(long, default_value = "wave5")]
        matrix: String,
    },
    /// Evaluate an exported `LLNN` neural checkpoint (`pol` + `az`) + 120-card CRN ablations into SQLite.
    EvalNn {
        #[arg(long)]
        model: PathBuf,
        /// Target SQLite DB path (defaults to `~/.local/share/lablife/solo-phase2.sqlite`).
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long, default_value_t = 10)]
        threads: usize,
        #[arg(long, default_value_t = 64)]
        games_per_tier: u32,
        #[arg(long, default_value_t = 64)]
        az_sims: usize,
        #[arg(long, default_value = "phase2")]
        run_prefix: String,
        /// Matrix selector: `wave5-final` (default, 16 solo-v7 Wave-5/5.5 crowned finalists/ladders), `wave5`, or `wave55`.
        #[arg(long, default_value = "wave5-final")]
        matrix: String,
    },
    /// Generate a stratified Round-00 widened `Ismcts128` + off-policy negative warm-start `LLRB` shard on CPU.
    Warmstart {
        #[arg(long, default_value = "checkpoints/solo-v7/replay-r00.lrb")]
        out: PathBuf,
        #[arg(long, default_value_t = 3200)]
        games: usize,
        #[arg(long, default_value_t = 10)]
        threads: usize,
        #[arg(long, default_value_t = 101)]
        seed_base: u64,
    },
    /// Diagnose an `LLNN` checkpoint's per-bucket policy accuracy, value calibration, and defeat reasons.
    Diagnose {
        #[arg(long)]
        model: PathBuf,
        #[arg(long)]
        shard_dir: Option<PathBuf>,
        #[arg(long, default_value_t = 0)]
        max_round: usize,
        #[arg(long, default_value_t = 16)]
        games: u32,
        #[arg(long, default_value_t = 0)]
        az_sims: usize,
        #[arg(long, default_value_t = 10)]
        threads: usize,
    },
    /// Average multiple `LLNN` checkpoints in f32 into one SWA `.llnn` file.
    Swa {
        #[arg(long)]
        out: PathBuf,
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
    /// Train Phase-2 Burn 0.22.1 Metal FP32 -> `LLNN` f16 Solo `AlphaZero` generalist (`--features metal-train`).
    #[cfg(feature = "metal-train")]
    Train {
        #[arg(long, default_value = "checkpoints/solo-v7")]
        checkpoint_dir: PathBuf,
        #[arg(long, default_value_t = 20)]
        rounds: usize,
        #[arg(long, default_value_t = false)]
        resume: bool,
        #[arg(long, default_value_t = false)]
        round0_only: bool,
        #[arg(long, default_value_t = 320)]
        games_per_round: usize,
        #[arg(long, default_value_t = 32)]
        fast_sims: usize,
        #[arg(long, default_value_t = 128)]
        full_sims: usize,
        #[arg(long, default_value_t = 96)]
        eval_sims: usize,
        #[arg(long, default_value_t = 180)]
        train_steps: usize,
        #[arg(long, default_value_t = 1.5e-4)]
        lr: f64,
        #[arg(long, default_value_t = 3200)]
        warmstart_games: usize,
        #[arg(long, default_value_t = 1600)]
        warmstart_steps: usize,
        #[arg(long)]
        init_llnn: Option<PathBuf>,
        #[arg(long, default_value_t = 10)]
        threads: usize,
    },
    /// Print top-ranked configs stored in a solo sweep SQLite DB.
    Summary {
        /// Source SQLite DB path (defaults to `~/.local/share/lablife/solo-sweep.sqlite`).
        #[arg(long)]
        db: Option<PathBuf>,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    init_tracing("lablife_solo_az=info,lablife_lab=info");
    let cli = Cli::parse();
    match cli.cmd {
        Command::Sweep {
            db,
            threads,
            games_per_tier,
            include_exp128,
            include_oracle128,
            run_prefix,
            matrix,
        } => {
            let db = db.unwrap_or_else(|| default_solo_db("solo-wave5.sqlite"));
            let stop_flag = Arc::new(AtomicBool::new(false));
            spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;
            cmd_sweep::run_sweep_command(
                db,
                threads,
                games_per_tier,
                include_exp128,
                include_oracle128,
                run_prefix,
                &matrix,
                &stop_flag,
            )
            .await?;
        }
        Command::EvalNn {
            model,
            db,
            threads,
            games_per_tier,
            az_sims,
            run_prefix,
            matrix,
        } => {
            let db = db.unwrap_or_else(|| default_solo_db("solo-phase2.sqlite"));
            let stop_flag = Arc::new(AtomicBool::new(false));
            spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;
            cmd_eval_nn::run_eval_nn(
                model,
                db,
                threads,
                games_per_tier,
                az_sims,
                run_prefix,
                matrix,
                &stop_flag,
            )
            .await?;
        }
        Command::Warmstart {
            out,
            games,
            threads,
            seed_base,
        } => {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads.max(1))
                .stack_size(8 * 1024 * 1024)
                .build_global()
                .context("configure rayon thread pool")?;
            let t0 = Instant::now();
            let ws = selfplay::run_warmstart_ismcts128_batch(games, seed_base)?;
            selfplay::save_solo_replay_shard(&ws.samples, &out)?;
            println!(
                "Generated warm-start LLRB shard {} ({} games, {} completed, {} samples, {} full, avg {:.1}t, arch wins {:?}) in {:.1}s",
                out.display(),
                ws.games,
                ws.completed,
                ws.samples.len(),
                ws.full_policy_samples,
                ws.avg_turns,
                ws.win_rates_by_arch,
                t0.elapsed().as_secs_f32()
            );
        }
        Command::Diagnose {
            model,
            shard_dir,
            max_round,
            games,
            az_sims,
            threads,
        } => {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads.max(1))
                .stack_size(8 * 1024 * 1024)
                .build_global()
                .context("configure rayon thread pool")?;
            cmd_diagnose::run_diagnose(&model, shard_dir.as_deref(), max_round, games, az_sims)?;
        }
        Command::Swa { out, inputs } => {
            let mut nets = Vec::with_capacity(inputs.len());
            for p in &inputs {
                let bytes =
                    std::fs::read(p).with_context(|| format!("read LLNN {}", p.display()))?;
                nets.push(
                    SoloFastNet::from_bytes(&bytes)
                        .map_err(|e| anyhow::anyhow!("decode LLNN {}: {e}", p.display()))?,
                );
            }
            let refs: Vec<&SoloFastNet> = nets.iter().collect();
            let swa = SoloFastNet::average(&refs).map_err(|e| anyhow::anyhow!(e))?;
            swa.validate_finite()
                .map_err(|e| anyhow::anyhow!("refusing to persist non-finite SWA LLNN: {e}"))?;
            let out_bytes = swa.to_bytes();
            atomic_write_bytes(&out, &out_bytes)
                .with_context(|| format!("atomic write SWA LLNN {}", out.display()))?;
            println!(
                "Averaged {} LLNN checkpoints -> {} ({} bytes)",
                nets.len(),
                out.display(),
                out_bytes.len()
            );
        }
        #[cfg(feature = "metal-train")]
        Command::Train {
            checkpoint_dir,
            rounds,
            resume,
            round0_only,
            games_per_round,
            fast_sims,
            full_sims,
            eval_sims,
            train_steps,
            lr,
            warmstart_games,
            warmstart_steps,
            init_llnn,
            threads,
        } => {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads.max(1))
                .stack_size(8 * 1024 * 1024)
                .build_global()
                .context("configure rayon thread pool")?;
            let stop_flag = Arc::new(AtomicBool::new(false));
            spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;
            let mut cfg = trainer::SoloTrainConfig {
                rounds,
                resume,
                round0_only,
                games_per_round,
                fast_sims,
                full_sims,
                eval_sims,
                train_steps_per_round: train_steps,
                learning_rate: lr,
                warmstart_games,
                warmstart_steps,
                init_llnn,
                checkpoint_dir,
                ..trainer::SoloTrainConfig::default()
            };
            cfg.rounds = cfg.rounds.max(1);
            trainer::run_solo_training(&cfg, &stop_flag)?;
        }
        Command::Summary { db } => {
            let db = db.unwrap_or_else(|| default_solo_db("solo-sweep.sqlite"));
            let pool = store::open_solo_db(&db).await?;
            let rows = load_summary_rows(&pool).await?;
            for (arch, label, total, sk, dr, tn, ae, w) in rows {
                let w_str = w.map_or_else(|| " n/a".to_owned(), |v| format!("{:>3.0}%", v * 100.0));
                println!(
                    "{arch:<22} | {label:<36} | Solo={total:>5.1} (SK={sk:>4.1} DR={dr:>4.1} TN={tn:>4.1} AE={ae:>4.1}) | W_clb={w_str}"
                );
            }
            store::checkpoint_and_close(pool).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_solo::config::SoloConfig;
    use lablife_solo_ai::{SoloEvalSummary, SoloScoreBreakdown};
    use std::collections::BTreeMap;

    #[test]
    fn sweep_cli_bool_flags_accept_explicit_false() {
        let defaults = Cli::try_parse_from(["lablife-solo-az", "sweep"]).expect("default sweep");
        let Command::Sweep {
            include_exp128,
            include_oracle128,
            ..
        } = defaults.cmd
        else {
            panic!("expected Sweep");
        };
        assert!(include_exp128);
        assert!(include_oracle128);

        let disabled = Cli::try_parse_from([
            "lablife-solo-az",
            "sweep",
            "--include-exp128",
            "false",
            "--include-oracle128",
            "false",
        ])
        .expect("explicit false sweep flags");
        let Command::Sweep {
            include_exp128,
            include_oracle128,
            ..
        } = disabled.cmd
        else {
            panic!("expected Sweep");
        };
        assert!(!include_exp128);
        assert!(!include_oracle128);

        let eq_disabled = Cli::try_parse_from([
            "lablife-solo-az",
            "sweep",
            "--include-exp128=false",
            "--include-oracle128=false",
        ])
        .expect("equals false sweep flags");
        let Command::Sweep {
            include_exp128,
            include_oracle128,
            ..
        } = eq_disabled.cmd
        else {
            panic!("expected Sweep");
        };
        assert!(!include_exp128);
        assert!(!include_oracle128);
    }

    #[tokio::test]
    async fn summary_handles_missing_clb32_eval_row_without_crashing() {
        struct TestTempDir(PathBuf);
        impl TestTempDir {
            fn new(prefix: &str) -> Self {
                static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let base = std::env::temp_dir();
                let pid = std::process::id();
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                loop {
                    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let name = format!("{prefix}-{pid}-{nanos}-{seq}");
                    let path = base.join(name);
                    match std::fs::create_dir(&path) {
                        Ok(()) => return Self(path),
                        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(err) => panic!("mkdir {}: {err}", path.display()),
                    }
                }
            }
        }
        impl Drop for TestTempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir = TestTempDir::new("lablife-solo-summary-null-test");
        let db_path = dir.0.join("partial.sqlite");
        let pool = store::open_solo_db(&db_path).await.expect("open db");
        store::insert_run(
            &pool,
            "run-partial",
            "2026-01-01T00:00:00Z",
            "deadbeef",
            "test-host",
            16,
            "partial run without clb32",
        )
        .await
        .expect("insert_run");

        let cfg_missing = SoloConfig::shadow_hunt_baseline();
        let cfg_present = SoloConfig::patron_tour_baseline();
        store::upsert_config(&pool, &cfg_missing)
            .await
            .expect("upsert missing");
        store::upsert_config(&pool, &cfg_present)
            .await
            .expect("upsert present");

        let score_hi = SoloScoreBreakdown {
            total: 84.5,
            sk: 80.0,
            dr: 82.0,
            tn: 88.0,
            ae: 90.0,
            sf: 85.0,
            mn: 75.0,
            pass_phase0: true,
            notes: "partial".into(),
        };
        let score_lo = SoloScoreBreakdown {
            total: 72.0,
            ..score_hi.clone()
        };
        store::insert_score(&pool, "run-partial", &cfg_missing.config_id(), &score_hi)
            .await
            .expect("score missing");
        store::insert_score(&pool, "run-partial", &cfg_present.config_id(), &score_lo)
            .await
            .expect("score present");

        // Insert `clb32` ONLY for `cfg_present`, leaving `cfg_missing` with NULL `clb32`!
        let eval_present = SoloEvalSummary {
            config_id: cfg_present.config_id(),
            archetype: cfg_present.archetype.key().to_owned(),
            label: cfg_present.label.clone(),
            agent_tier: "clb32".to_owned(),
            num_games: 16,
            win_rate: 0.45,
            avg_turns: 15.0,
            avg_progress_norm: 0.72,
            zero_exit_rate: 0.05,
            pure_rotary_rate: 0.04,
            stall_rotary_rate: 0.01,
            unique_coord_ratio: 0.9,
            charm_cmd_pick_rate: 0.45,
            charm_cmd_offer_rate: 2.0,
            sanctuary_use_rate: 0.5,
            clutch_rate: 0.25,
            walking_dead_frac: 0.05,
            avg_q_gap: 0.08,
            avg_max_no_progress: 3.0,
            min_power_pick_rate: 0.2,
            defeat_reasons: BTreeMap::new(),
            power_offered: [10; 16],
            power_picked: [4; 16],
            mode_metrics: BTreeMap::new(),
        };
        store::insert_eval(&pool, "run-partial", &eval_present)
            .await
            .expect("insert_eval");

        let rows = load_summary_rows(&pool).await.expect("summary query");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1, cfg_missing.label);
        assert!(
            rows[0].7.is_none(),
            "missing clb32 must decode cleanly as None"
        );
        assert_eq!(rows[1].1, cfg_present.label);
        assert!((rows[1].7.expect("present clb32") - 0.45).abs() < 1e-6);

        store::checkpoint_and_close(pool).await.expect("close");
    }
}
