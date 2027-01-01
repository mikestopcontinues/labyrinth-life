use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;
use lablife_train::bayes_explorer::{BayesExploreCliConfig, run_bayes_explore};
use lablife_train::bayes_worker::run_bayes_worker;
use lablife_train::calibration_gate::{run_dual_calibration_gate, run_wave_b_diagnostics};
use lablife_train::eval::{
    evaluate_round_suite, run_balance_lab, run_balance_sweep, run_capability_study, run_perf_bench,
    run_search_diagnostics, run_tier_calibration, run_variant_fun_harness,
};
use lablife_train::rules_lab::{run_asha_sweep, run_rules_lab, run_rules_lab_calibration};
#[cfg(feature = "metal-train")]
use lablife_train::trainer::{TrainConfig, run_training};
use lablife_train::trainer_guards::load_fast_net_from_checkpoint;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "lablife-az",
    about = "Pure-Rust Burn AlphaZero trainer & Bayesian explorer for Labyrinth Life (v13)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Train emergent Burn Metal GPU `AlphaZero` across Round 0 -> Round N until Elo convergence
    Train {
        #[arg(long, default_value_t = 12)]
        rounds: usize,
        #[arg(long)]
        max_rounds: Option<usize>,
        #[arg(long, default_value_t = false)]
        stop_on_plateau: bool,
        #[arg(long, default_value_t = 15.0)]
        plateau_min_gain_elo: f32,
        #[arg(long, default_value_t = 2)]
        plateau_patience: usize,
        #[arg(long, default_value_t = false)]
        resume: bool,
        #[arg(long, default_value_t = 200)]
        games_per_round: usize,
        #[arg(long, default_value_t = 24)]
        fast_sims: usize,
        #[arg(long, default_value_t = 200)]
        full_sims: usize,
        #[arg(long, default_value_t = 0.35)]
        full_prob: f64,
        #[arg(long, default_value_t = 256)]
        batch_size: usize,
        #[arg(long, default_value_t = 220)]
        train_steps: usize,
        #[arg(long, default_value_t = 240_000)]
        replay_capacity: usize,
        #[arg(long, default_value_t = 1.6e-4)]
        lr: f64,
        #[arg(long, default_value_t = 48)]
        eval_sims: usize,
        #[arg(long, default_value_t = 20)]
        eval_games: usize,
        #[arg(long, default_value = "checkpoints/generalist-v13-film")]
        checkpoint_dir: PathBuf,
        #[arg(long)]
        init_checkpoint: Option<PathBuf>,
        #[arg(long, default_value_t = 0)]
        warmstart_games: usize,
        #[arg(long, default_value_t = 400)]
        warmstart_steps: usize,
    },
    /// Benchmark one or more checkpoints across Canonical + held-out OOD Robustness suites
    Arena {
        #[arg(long, required = true)]
        checkpoints: Vec<PathBuf>,
        #[arg(long, default_value_t = 64)]
        sims: usize,
        #[arg(long, default_value_t = 32)]
        games: usize,
    },
    /// Calibrate the 5 `AlphaZero` difficulty tiers (Novice..Master) against Easy/Medium/Hard
    Calibrate {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 40)]
        games: usize,
    },
    /// Run a full 2P..6P Flat-7 & multi-target balance telemetry sweep with a trained checkpoint
    Sweep {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 48)]
        sims: usize,
        #[arg(long, default_value_t = 40)]
        games: usize,
    },
    /// Export a Burn .bpk checkpoint into a compact LLNN (f16) binary for browser WASM inference
    ExportWeights {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Run a capability & skill-normalization study (search scaling, horizon, 2P-6P compression)
    Study {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 30)]
        games: usize,
        #[arg(long)]
        out: PathBuf,
    },
    /// Micro-profile MCTS, encoder, and `FastNet` throughput before training
    Bench {
        #[arg(long)]
        checkpoint: Option<PathBuf>,
    },
    /// Run the Strategy & Fun Variant Comparison Harness across Canonical + extended rulesets
    Variants {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 24)]
        games: usize,
        #[arg(long)]
        out: PathBuf,
    },
    /// Diagnose raw policy quality and Gumbel vs FPU-PUCT search scaling on checkpoints
    Diagnose {
        #[arg(long, required = true)]
        checkpoints: Vec<PathBuf>,
        #[arg(long, default_value_t = 24)]
        games: usize,
    },
    /// Average multiple checkpoints via Stochastic Weight Averaging (SWA) and export LLNN weights
    Swa {
        #[arg(long, required = true)]
        checkpoints: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Run v13 Sanctuary Lab (Stage 1) and factorial matrix (Stage 2)
    BalanceLab {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 1)]
        stage: u8,
        #[arg(long, default_value_t = 8)]
        games: usize,
        /// Sanctuary scope (`self-or-perim`, `self-and-perim`, `card-only`, `self-or-card`, `self-and-card`)
        #[arg(long, default_value = "self-or-perim")]
        sanctuary_mode: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Run per-slice evaluator calibration audit (AZ-32 T=0 vs debiased Hard + Brier across all slices)
    CalibrateRules {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 24)]
        games: usize,
    },
    /// Run base-game-first high-precision rules lab (`10`/`1`/`2`/`3`)
    RulesLab {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 1)]
        wave: u8,
        #[arg(long, default_value_t = 24)]
        games: usize,
        #[arg(long)]
        incoherent_games: Option<usize>,
        #[arg(long)]
        from_wave: Option<PathBuf>,
        #[arg(long)]
        power_pkgs: Option<String>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Run GPU-batched prefix-preserving CRN ASHA over a custom JSON spec list
    AshaSweep {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long)]
        spec_file: PathBuf,
        #[arg(long, default_value_t = 21)]
        wave: u8,
        #[arg(long, default_value = "2,4,6")]
        players: String,
        #[arg(long, default_value = "12,24,60,180")]
        rungs: String,
        #[arg(long, default_value = "48,24,12")]
        keep: String,
        #[arg(long, default_value_t = 10)]
        workers: usize,
        #[arg(long, default_value_t = 96)]
        fibers_per_bank: usize,
        #[arg(long)]
        out: PathBuf,
    },
    /// Persistent Metal GPU batch worker for the Streaming Rate-Shrunk Bayesian Explorer (JSONL stdin/stdout)
    BayesWorker {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long, default_value_t = 30)]
        wave: u8,
        #[arg(long, default_value_t = 8)]
        workers: usize,
        #[arg(long, default_value_t = 160)]
        fibers_per_bank: usize,
    },
    /// Pure-Rust Streaming Rate-Shrunk Bayesian Explorer (direct Metal GPU + sqlx SQLite WAL, zero TS IPC)
    BayesExplore {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value = "alphazero-generalist-v13.llnn")]
        model_label: String,
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        sweep_config: PathBuf,
        #[arg(long)]
        sqlite_path: PathBuf,
        #[arg(long)]
        loops_path: PathBuf,
        #[arg(long)]
        sweep_status_path: PathBuf,
        #[arg(long)]
        cohorts_path: PathBuf,
        #[arg(long, default_value_t = 30)]
        wave: u8,
        #[arg(long)]
        workers: Option<usize>,
        #[arg(long, default_value_t = 160)]
        fibers_per_bank: usize,
        #[arg(long, default_value_t = 1_000_000)]
        max_iterations: u64,
        #[arg(long, default_value_t = 0)]
        max_games: u64,
        #[arg(long, default_value_t = 120)]
        mc_draws: usize,
        #[arg(long, default_value_t = false)]
        continuous: bool,
        #[arg(long, default_value_t = false)]
        dry_run: bool,
        #[arg(long, default_value_t = false)]
        load_wal_in_dry_run: bool,
    },
    /// Run strict v13 Dual Calibration Gate (`>=65%` vs Hard + monotonic `112>32>0` + Brier `<0.18`)
    DualGate {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 24)]
        games: usize,
        #[arg(long, default_value_t = false)]
        strict: bool,
    },
    /// Run paired-CRN v13 mechanic diagnostic screen on Metal GPU
    WaveBDiag {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 36)]
        games: usize,
        #[arg(long, default_value = "wave-b-diag.json")]
        out: PathBuf,
    },
    /// Run Stage-0 zero-GPU smoke test across all 14 v13 axes and every active option
    SmokeV13 {
        #[arg(long, default_value_t = 4)]
        games: usize,
    },
}

fn parse_csv_usize(raw: &str, label: &str) -> Result<Vec<usize>> {
    raw.split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            s.trim()
                .parse::<usize>()
                .with_context(|| format!("parse {label} entry `{}`", s.trim()))
        })
        .collect()
}

#[cfg(all(feature = "metal-train", target_os = "macos"))]
fn acquire_metal_gpu_lease(command: &Commands) -> Result<Option<lablife_store::GpuLease>> {
    let cmd_name = match command {
        Commands::Train { .. } => Some("lablife-az train"),
        Commands::Arena { .. } => Some("lablife-az arena"),
        Commands::AshaSweep { .. } => Some("lablife-az asha-sweep"),
        Commands::BayesWorker { .. } => Some("lablife-az bayes-worker"),
        Commands::BayesExplore { dry_run: false, .. } => Some("lablife-az bayes-explore"),
        Commands::DualGate { .. } => Some("lablife-az dual-gate"),
        Commands::WaveBDiag { .. } => Some("lablife-az wave-b-diag"),
        Commands::BayesExplore { dry_run: true, .. }
        | Commands::Calibrate { .. }
        | Commands::Sweep { .. }
        | Commands::ExportWeights { .. }
        | Commands::Study { .. }
        | Commands::Bench { .. }
        | Commands::Variants { .. }
        | Commands::Diagnose { .. }
        | Commands::Swa { .. }
        | Commands::BalanceLab { .. }
        | Commands::CalibrateRules { .. }
        | Commands::RulesLab { .. }
        | Commands::SmokeV13 { .. } => None,
    };
    let Some(name) = cmd_name else {
        return Ok(None);
    };
    Ok(Some(
        lablife_store::GpuLease::acquire("ll-multi-rules", name)
            .with_context(|| format!("acquire Metal GPU lease for `{name}`"))?,
    ))
}

fn main() -> Result<()> {
    lablife_store::io::init_tracing("lablife_az=info,lablife_store=info");
    let cli = Cli::parse();
    #[cfg(all(feature = "metal-train", target_os = "macos"))]
    let _gpu_lease = acquire_metal_gpu_lease(&cli.command)?;
    match cli.command {
        #[cfg(feature = "metal-train")]
        Commands::Train {
            rounds,
            max_rounds,
            stop_on_plateau,
            plateau_min_gain_elo,
            plateau_patience,
            resume,
            games_per_round,
            fast_sims,
            full_sims,
            full_prob,
            batch_size,
            train_steps,
            replay_capacity,
            lr,
            eval_sims,
            eval_games,
            checkpoint_dir,
            init_checkpoint,
            warmstart_games,
            warmstart_steps,
        } => {
            let resolved_max_rounds = max_rounds.unwrap_or(if stop_on_plateau {
                rounds.max(24)
            } else {
                rounds
            });
            let cfg = TrainConfig {
                rounds,
                max_rounds: resolved_max_rounds,
                stop_on_plateau,
                plateau_min_gain_elo,
                plateau_patience,
                resume,
                games_per_round,
                fast_sims,
                full_sims,
                full_prob,
                batch_size,
                train_steps_per_round: train_steps,
                replay_capacity,
                learning_rate: lr,
                eval_sims,
                eval_games,
                checkpoint_dir,
                init_checkpoint,
                warmstart_games,
                warmstart_steps,
                ..TrainConfig::default()
            };
            run_training(&cfg)?;
        }
        #[cfg(not(feature = "metal-train"))]
        Commands::Train { .. } => {
            bail!(
                "`lablife-az train` requires `--features metal-train` (Burn Metal GPU backend is disabled in default CPU-only builds)"
            );
        }
        Commands::Arena {
            checkpoints,
            sims,
            games,
        } => {
            let mut prev: Option<lablife_ai::FastNet> = None;
            for ckpt in &checkpoints {
                println!(
                    "\n=== Arena: {} ({sims} MCTS sims, {games}g/match) ===",
                    ckpt.display()
                );
                let net = load_fast_net_from_checkpoint(ckpt)?;
                let r = evaluate_round_suite(&net, prev.as_ref(), sims, games)?;
                println!(
                    "  Canonical Elo: {:>5.0} | 2P vs Easy {:>5.1}% | Med {:>5.1}% | Hard {:>5.1}% | 4P vs 3xMed {:>5.1}% | 3xHard {:>5.1}%",
                    r.canon_elo,
                    r.canon_2p_vs_easy * 100.0,
                    r.canon_2p_vs_med * 100.0,
                    r.canon_2p_vs_hard * 100.0,
                    r.canon_4p_vs_med * 100.0,
                    r.canon_4p_vs_hard * 100.0,
                );
                println!(
                    "  v13 OOD Elo  : {:>5.0} | Open2P(H) {:>5.1}% | CardSanc2P(H) {:>5.1}% | PM18-3P(H) {:>5.1}% | Charm4P(M) {:>5.1}% | VoidHand3P(M) {:>5.1}% | Phil2P(H) {:>5.1}% | TP-3P(H) {:>5.1}%",
                    r.ood_elo,
                    r.ood_sub_a_2p_vs_hard * 100.0,
                    r.ood_sub_b_2p_vs_hard * 100.0,
                    r.ood_playmat_3p_vs_hard * 100.0,
                    r.ood_sd_4p_vs_med * 100.0,
                    r.ood_skyscraper_3p_vs_med * 100.0,
                    r.ood_choice_adj_2p_vs_hard * 100.0,
                    r.ood_avatar_3p_vs_hard * 100.0,
                );
                if let Some(wp) = r.vs_prev_best_2p {
                    println!("  vs Previous  : {:>5.1}%", wp * 100.0);
                }
                println!("  Combined Elo : {:>5.0}", r.combined_elo);
                prev = Some(net);
            }
        }
        Commands::Calibrate { checkpoint, games } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_tier_calibration(&net, games)?;
        }
        Commands::Sweep {
            checkpoint,
            sims,
            games,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_balance_sweep(&net, sims, games)?;
        }
        Commands::ExportWeights { checkpoint, out } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            lablife_train::trainer_guards::validate_fast_net_finite(&net).map_err(|e| {
                anyhow!(
                    "refusing to export non-finite weights from {}: {e}",
                    checkpoint.display()
                )
            })?;
            let bytes = net.to_bytes();
            lablife_store::io::atomic_write_bytes(&out, &bytes)
                .with_context(|| format!("write LLNN weights to {}", out.display()))?;
            println!(
                "Exported {} ({:.2} MB LLNN f16) -> {}",
                checkpoint.display(),
                (bytes.len() as f64) / (1024.0 * 1024.0),
                out.display()
            );
        }
        Commands::Study {
            checkpoint,
            games,
            out,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_capability_study(&net, games, &out)?;
        }
        Commands::Bench { checkpoint } => {
            let net = if let Some(ckpt) = checkpoint {
                load_fast_net_from_checkpoint(&ckpt)?
            } else {
                lablife_ai::fast_net::FastNet::deterministic_random(42)
            };
            run_perf_bench(&net)?;
        }
        Commands::Variants {
            checkpoint,
            games,
            out,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_variant_fun_harness(&net, games, &out)?;
        }
        Commands::Diagnose { checkpoints, games } => {
            let mut loaded: Vec<(String, lablife_ai::FastNet)> =
                Vec::with_capacity(checkpoints.len());
            for p in &checkpoints {
                let name = p.file_stem().map_or_else(
                    || p.display().to_string(),
                    |s| s.to_string_lossy().into_owned(),
                );
                loaded.push((name, load_fast_net_from_checkpoint(p)?));
            }
            run_search_diagnostics(&loaded, games)?;
        }
        Commands::Swa { checkpoints, out } => {
            let mut nets: Vec<lablife_ai::FastNet> = Vec::with_capacity(checkpoints.len());
            for p in &checkpoints {
                nets.push(load_fast_net_from_checkpoint(p)?);
            }
            let refs: Vec<&lablife_ai::FastNet> = nets.iter().collect();
            let avg = lablife_ai::FastNet::average(&refs)
                .map_err(|e| anyhow!("SWA average FastNet: {e}"))?;
            lablife_train::trainer_guards::validate_fast_net_finite(&avg)
                .map_err(|e| anyhow!("refusing to export non-finite SWA weights: {e}"))?;
            let bytes = avg.to_bytes();
            lablife_store::io::atomic_write_bytes(&out, &bytes)
                .with_context(|| format!("write SWA LLNN weights to {}", out.display()))?;
            println!(
                "SWA-averaged {} checkpoints ({:.2} MB LLNN f16) -> {}",
                checkpoints.len(),
                (bytes.len() as f64) / (1024.0 * 1024.0),
                out.display()
            );
        }
        Commands::BalanceLab {
            checkpoint,
            stage,
            games,
            sanctuary_mode,
            out,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_balance_lab(&net, stage, games, &sanctuary_mode, &out)?;
        }
        Commands::CalibrateRules { checkpoint, games } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_rules_lab_calibration(&net, games)?;
        }
        Commands::RulesLab {
            checkpoint,
            wave,
            games,
            incoherent_games,
            from_wave,
            power_pkgs,
            out,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_rules_lab(
                &net,
                wave,
                games,
                incoherent_games,
                from_wave.as_deref(),
                power_pkgs.as_deref(),
                &out,
            )?;
        }
        Commands::AshaSweep {
            checkpoint,
            spec_file,
            wave,
            players,
            rungs,
            keep,
            workers,
            fibers_per_bank,
            out,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            let p_vec = parse_csv_usize(&players, "player count")?;
            let r_vec = parse_csv_usize(&rungs, "rung")?;
            let k_vec = parse_csv_usize(&keep, "keep count")?;
            run_asha_sweep(
                &net,
                &spec_file,
                wave,
                &p_vec,
                &r_vec,
                &k_vec,
                workers,
                fibers_per_bank,
                &out,
            )?;
        }
        Commands::BayesWorker {
            checkpoint,
            state_dir,
            wave,
            workers,
            fibers_per_bank,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_bayes_worker(&net, &state_dir, wave, workers, fibers_per_bank)?;
        }
        Commands::BayesExplore {
            checkpoint,
            model_label,
            state_dir,
            sweep_config,
            sqlite_path,
            loops_path,
            sweep_status_path,
            cohorts_path,
            wave,
            workers,
            fibers_per_bank,
            max_iterations,
            max_games,
            mc_draws,
            continuous,
            dry_run,
            load_wal_in_dry_run,
        } => {
            let cfg = BayesExploreCliConfig {
                checkpoint,
                model_label,
                state_dir,
                sweep_config_path: sweep_config,
                sqlite_path,
                loops_path,
                sweep_status_path,
                cohorts_path,
                wave,
                workers: workers
                    .unwrap_or_else(lablife_train::bayes_explorer::system_default_bayes_workers),
                fibers_per_bank,
                max_iterations,
                max_games,
                mc_draws,
                continuous,
                dry_run,
                load_wal_in_dry_run,
            };
            run_bayes_explore(&cfg)?;
        }
        Commands::DualGate {
            checkpoint,
            games,
            strict,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            let ok = run_dual_calibration_gate(&net, games, strict)?;
            if strict && !ok {
                bail!("dual calibration gate failed under --strict");
            }
        }
        Commands::WaveBDiag {
            checkpoint,
            games,
            out,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint)?;
            run_wave_b_diagnostics(&net, games, &out)?;
        }
        Commands::SmokeV13 { games } => {
            let report = lablife_train::smoke_v13::run_v13_smoke(games)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
    }
    Ok(())
}
