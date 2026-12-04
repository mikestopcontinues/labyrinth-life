use clap::{Parser, Subcommand};
use labyrinth_train::eval::{SeatAgent, run_arena_match, run_balance_sweep};
use labyrinth_train::trainer::{TrainConfig, load_fast_net_from_checkpoint, run_training};
use labyrinth_ai::heuristic::AiDifficulty;
use labyrinth_rules::types::RulesetConfig;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "labyrinth-az", about = "Pure-Rust Burn AlphaZero for Labyrinth Life")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Train generalist Burn WGPU (Metal GPU) AlphaZero checkpoints across 2P..6P & rulesets
    Train {
        #[arg(long, default_value_t = 25)]
        iterations: usize,
        #[arg(long, default_value_t = 48)]
        games_per_iter: usize,
        #[arg(long, default_value_t = 32)]
        mcts_sims: usize,
        #[arg(long, default_value_t = 256)]
        batch_size: usize,
        #[arg(long, default_value_t = 40)]
        train_steps: usize,
        #[arg(long, default_value = "checkpoints/generalist-v1")]
        checkpoint_dir: PathBuf,
        #[arg(long, default_value_t = 5)]
        checkpoint_every: usize,
        #[arg(long, default_value_t = 0)]
        warmstart_games: usize,
        #[arg(long, default_value_t = 400)]
        warmstart_steps: usize,
    },
    /// Benchmark one or more checkpoints head-to-head against Stage-1 Easy / Medium / Hard AI
    Arena {
        #[arg(long, required = true)]
        checkpoints: Vec<PathBuf>,
        #[arg(long, default_value_t = 48)]
        sims: usize,
        #[arg(long, default_value_t = 40)]
        games: usize,
    },
    /// Run a full 2P..6P Flat-7 & multi-target balance telemetry sweep with a trained checkpoint
    Sweep {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long, default_value_t = 32)]
        sims: usize,
        #[arg(long, default_value_t = 40)]
        games: usize,
    },
    /// Export a Burn .bpk checkpoint into a compact LAZ1 binary for browser WASM inference
    ExportWeights {
        #[arg(long)]
        checkpoint: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Commands::Train {
            iterations,
            games_per_iter,
            mcts_sims,
            batch_size,
            train_steps,
            checkpoint_dir,
            checkpoint_every,
            warmstart_games,
            warmstart_steps,
        } => {
            let cfg = TrainConfig {
                iterations,
                games_per_iter,
                mcts_sims,
                batch_size,
                train_steps_per_iter: train_steps,
                checkpoint_dir,
                checkpoint_every,
                warmstart_games,
                warmstart_steps,
                ..TrainConfig::default()
            };
            run_training(&cfg);
        }
        Commands::Arena {
            checkpoints,
            sims,
            games,
        } => {
            let canon = RulesetConfig::canonical();
            let playmat = RulesetConfig::infinite_playmat();
            for ckpt in &checkpoints {
                println!("\n=== Arena: {} ({sims} MCTS sims, {games}g/match) ===", ckpt.display());
                let net = load_fast_net_from_checkpoint(ckpt);
                let az = SeatAgent::AlphaZero { net: &net, sims };

                let r_e = run_arena_match("2p-easy", &[az, SeatAgent::Heuristic(AiDifficulty::Easy)], 7, &canon, games);
                let r_m = run_arena_match("2p-med", &[az, SeatAgent::Heuristic(AiDifficulty::Medium)], 7, &canon, games);
                let r_h = run_arena_match("2p-hard", &[az, SeatAgent::Heuristic(AiDifficulty::Hard)], 7, &canon, games);
                let r_4m = run_arena_match(
                    "4p-med",
                    &[
                        az,
                        SeatAgent::Heuristic(AiDifficulty::Medium),
                        SeatAgent::Heuristic(AiDifficulty::Medium),
                        SeatAgent::Heuristic(AiDifficulty::Medium),
                    ],
                    7,
                    &canon,
                    games,
                );
                let r_4h = run_arena_match(
                    "4p-hard",
                    &[
                        az,
                        SeatAgent::Heuristic(AiDifficulty::Hard),
                        SeatAgent::Heuristic(AiDifficulty::Hard),
                        SeatAgent::Heuristic(AiDifficulty::Hard),
                    ],
                    7,
                    &canon,
                    games,
                );
                let r_pm = run_arena_match("2p-pm-hard", &[az, SeatAgent::Heuristic(AiDifficulty::Hard)], 7, &playmat, games);

                println!("  2P Flat-7 vs Easy   : AZ {:>5.1}% | turns {:>4.1}", r_e.win_rates[0] * 100.0, r_e.avg_turns);
                println!("  2P Flat-7 vs Medium : AZ {:>5.1}% | turns {:>4.1}", r_m.win_rates[0] * 100.0, r_m.avg_turns);
                println!("  2P Flat-7 vs Hard   : AZ {:>5.1}% | turns {:>4.1}", r_h.win_rates[0] * 100.0, r_h.avg_turns);
                println!("  4P Flat-7 vs 3x Med : AZ {:>5.1}% (fair 25%) | turns {:>4.1}", r_4m.win_rates[0] * 100.0, r_4m.avg_turns);
                println!("  4P Flat-7 vs 3x Hard: AZ {:>5.1}% (fair 25%) | turns {:>4.1}", r_4h.win_rates[0] * 100.0, r_4h.avg_turns);
                println!("  2P Playmat vs Hard  : AZ {:>5.1}% | turns {:>4.1}", r_pm.win_rates[0] * 100.0, r_pm.avg_turns);
            }
        }
        Commands::Sweep {
            checkpoint,
            sims,
            games,
        } => {
            let net = load_fast_net_from_checkpoint(&checkpoint);
            run_balance_sweep(&net, sims, games);
        }
        Commands::ExportWeights { checkpoint, out } => {
            let net = load_fast_net_from_checkpoint(&checkpoint);
            let bytes = net.to_bytes();
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).expect("create output parent dir");
            }
            std::fs::write(&out, &bytes).expect("write LAZ1 weights");
            println!(
                "Exported {} ({:.2} MB) -> {}",
                checkpoint.display(),
                (bytes.len() as f64) / (1024.0 * 1024.0),
                out.display()
            );
        }
    }
}
