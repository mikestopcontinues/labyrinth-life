#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

mod bayes;
mod cmd_diagnose;
mod cmd_eval_nn;
mod cmd_sweep;
mod confirm;
mod deck_mode;
mod matrix;
#[cfg(feature = "metal-train")]
mod nn_model;
mod provenance;
mod rng_seed;
mod selfplay;
mod store;
#[cfg(feature = "metal-train")]
mod trainer;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lablife_solo_ai::SoloFastNet;
use lablife_store::io::{
    atomic_write_bytes, init_tracing, resolve_default_data_dir, spawn_shutdown_signal_listener,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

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
    /// Run the unified CPU/Rayon 2-stage multi-fidelity Cross-Mode Solo Bayesian Explorer.
    BayesExplore {
        /// Target SQLite DB path (defaults to `~/.local/share/lablife/solo-bayes-wave6.sqlite`).
        #[arg(long)]
        db: Option<PathBuf>,
        /// Optional hot-reloadable sweep config JSON path (defaults to `<db-parent>/solo-sweep-config.json`).
        #[arg(long)]
        sweep_config: Option<PathBuf>,
        /// Optional `LLNN` checkpoint path. Omitting runs OOD-free heuristic mode (`Exp128`+`Orc128`); passing `--model` opts into neural `AZ`+`Oracle` and fails loudly if missing.
        #[arg(long)]
        model: Option<PathBuf>,
        #[arg(long, default_value_t = 6)]
        threads: usize,
        /// Number of adaptive batches to execute after Batch-0 anchors (`0` = run continuously until `SIGINT`/`SIGTERM`).
        #[arg(long, default_value_t = 0)]
        batches: usize,
        /// Explicit alias for `--batches 0` (run continuously until `SIGINT`/`SIGTERM`). Errors if combined with `--batches > 0`.
        #[arg(long, default_value_t = false)]
        continuous: bool,
        /// Deck generation mode: `canonical` (fixed research deck) or `per-seed` (Playtest transfer distribution).
        #[arg(long, value_enum, default_value_t = deck_mode::SoloDeckMode::Canonical)]
        deck_mode: deck_mode::SoloDeckMode,
        /// Also seed confirmed Wave-2 per-seed champions (`shadow-4`, `tour-3`, `auditor-4`, `twin-4`) in Batch 0.
        #[arg(long, default_value_t = false)]
        seed_champions: bool,
        #[arg(
            long,
            default_value_t = lablife_audience::solo_space::solo_wave6_default_sampler_config().screen_budget
        )]
        screen_budget: usize,
        #[arg(
            long,
            default_value_t = lablife_audience::solo_space::solo_wave6_default_sampler_config().promote_budget
        )]
        promote_budget: usize,
        #[arg(long, default_value_t = 32)]
        screen_games: u32,
        #[arg(long, default_value_t = 96)]
        promote_games: u32,
        /// Maximum primary games per cell (CLI must be `>= --promote-games`; set `maxCellGames: 0` in `solo-sweep-config.json` for uncapped doubling in `+768g` steps).
        #[arg(long, default_value_t = bayes::DEFAULT_MAX_CELL_GAMES)]
        max_cell_games: u32,
        #[arg(long, default_value_t = 128)]
        az_sims: usize,
        #[arg(long, default_value_t = 64)]
        oracle_games: u32,
        #[arg(
            long,
            default_value_t = lablife_audience::solo_space::solo_wave6_default_sampler_config().frontier_alpha
        )]
        frontier_alpha: f64,
        #[arg(
            long,
            default_value_t = lablife_audience::solo_space::solo_wave6_default_sampler_config().min_per_mode_screen
        )]
        min_per_mode_screen: usize,
        #[arg(long, default_value_t = 3)]
        min_pairs_per_mode: usize,
        #[arg(long, default_value_t = 7.40)]
        base_mp_bgg: f64,
        #[arg(long, default_value_t = 2026)]
        seed: u64,
    },
    /// Run an isolated fixed-manifest confirmation suite across all 5 tiers and independent ablations.
    Confirm(confirm::ConfirmArgs),
    /// Print top-ranked configs stored in a solo sweep SQLite DB.
    Summary {
        /// Source SQLite DB path (defaults to `~/.local/share/lablife/solo-sweep.sqlite`).
        #[arg(long)]
        db: Option<PathBuf>,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    init_tracing("lablife_solo_az=info,lablife_store=info");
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
            #[cfg(target_os = "macos")]
            let _gpu_lease =
                lablife_store::GpuLease::acquire("ll-solo-rules", "lablife-solo-az train")
                    .context("acquire Metal GPU lease for `lablife-solo-az train`")?;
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
        Command::BayesExplore {
            db,
            sweep_config,
            model,
            threads,
            batches,
            continuous,
            deck_mode,
            seed_champions,
            screen_budget,
            promote_budget,
            screen_games,
            promote_games,
            max_cell_games,
            az_sims,
            oracle_games,
            frontier_alpha,
            min_per_mode_screen,
            min_pairs_per_mode,
            base_mp_bgg,
            seed,
        } => {
            if continuous && batches > 0 {
                anyhow::bail!("cannot combine --continuous with --batches {batches}");
            }
            let db = db.unwrap_or_else(|| default_solo_db("solo-bayes-wave6.sqlite"));
            let stop_flag = Arc::new(AtomicBool::new(false));
            spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;
            let args = bayes::BayesExploreArgs {
                db,
                model,
                threads,
                batches: if continuous { 0 } else { batches },
                screen_budget,
                promote_budget,
                screen_games,
                promote_games,
                max_cell_games,
                az_sims,
                oracle_games,
                frontier_alpha,
                min_per_mode_screen,
                min_pairs_per_mode,
                base_mp_bgg,
                solo_voter_share: bayes::BayesExploreArgs::with_defaults(PathBuf::new(), None)
                    .solo_voter_share,
                seed,
                deck_mode,
                seed_anchors: true,
                seed_champions,
                sweep_config,
            };
            bayes::run_bayes_explore(args, &stop_flag).await?;
        }
        Command::Confirm(args) => {
            let stop_flag = Arc::new(AtomicBool::new(false));
            spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;
            confirm::run_confirm(args, &stop_flag).await?;
        }
        Command::Summary { db } => {
            let db = db.unwrap_or_else(|| default_solo_db("solo-sweep.sqlite"));
            let writer = store::open_solo_db(&db).await?;
            let rows = store::load_summary_rows(&writer).await?;
            for row in rows {
                let w_str = row
                    .clb32_win_rate
                    .map_or_else(|| " n/a".to_owned(), |v| format!("{:>3.0}%", v * 100.0));
                println!(
                    "{:<22} | {:<36} | Solo={:>5.1} (SK={:>4.1} DR={:>4.1} TN={:>4.1} AE={:>4.1}) | W_clb={w_str}",
                    row.archetype, row.label, row.total, row.sk, row.dr, row.tn, row.ae
                );
            }
            store::checkpoint_and_close(writer).await?;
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
        let dir = tempfile::Builder::new()
            .prefix("lablife-solo-summary-null-test-")
            .tempdir()
            .expect("create temp dir");
        let db_path = dir.path().join("partial.sqlite");
        let writer = store::open_solo_db(&db_path).await.expect("open db");
        let run_meta = lablife_store::io::RunMetadata {
            run_id: "run-partial".to_owned(),
            command: "lablife-solo-az test".to_owned(),
            git_sha: "deadbeef".to_owned(),
            git_dirty: false,
            started_at: "2026-01-01T00:00:00Z".to_owned(),
            host: "test-host".to_owned(),
            config_hash: "0000000000000000".to_owned(),
            parent_model_sha256: None,
            rng_seed: None,
        };
        store::insert_run(
            &writer,
            "run-partial",
            &run_meta,
            16,
            "partial run without clb32",
        )
        .await
        .expect("insert_run");

        let cfg_missing = SoloConfig::shadow_hunt_baseline();
        let cfg_present = SoloConfig::patron_tour_baseline();
        store::upsert_config(&writer, &cfg_missing)
            .await
            .expect("upsert missing");
        store::upsert_config(&writer, &cfg_present)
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
        store::insert_score(&writer, "run-partial", &cfg_missing.config_id(), &score_hi)
            .await
            .expect("score missing");
        store::insert_score(&writer, "run-partial", &cfg_present.config_id(), &score_lo)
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
        store::insert_eval(&writer, "run-partial", &eval_present)
            .await
            .expect("insert_eval");

        let rows = store::load_summary_rows(&writer)
            .await
            .expect("summary query");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, cfg_missing.label);
        assert!(
            rows[0].clb32_win_rate.is_none(),
            "missing clb32 must decode cleanly as None"
        );
        assert_eq!(rows[1].label, cfg_present.label);
        assert!((rows[1].clb32_win_rate.expect("present clb32") - 0.45).abs() < 1e-6);

        store::checkpoint_and_close(writer).await.expect("close");
    }
}
