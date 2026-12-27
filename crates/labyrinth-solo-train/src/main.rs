mod matrix;
#[cfg(feature = "metal-train")]
mod nn_model;
mod selfplay;
mod store;
#[cfg(feature = "metal-train")]
mod trainer;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use jiff::Timestamp;
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::default_canonical_deck;
use labyrinth_solo::config::SoloConfig;
use labyrinth_solo_ai::{
    compute_solo_score, measure_identity_policy_jsd, measure_identity_policy_jsd_with_net,
    measure_paired_crn_policy_jsd, measure_paired_crn_policy_jsd_with_net, play_solo_game,
    play_solo_game_with_net, summarize_results, SoloAblationSignal, SoloAgentConfig,
    SoloAgentTier, SoloEvalSummary, SoloFastNet, SoloGumbelConfig,
};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

type SummaryRow = (String, String, f64, f64, f64, f64, f64, f64);

struct BaseEvalBundle {
    cfg: SoloConfig,
    rnd: SoloEvalSummary,
    grd: SoloEvalSummary,
    clb: SoloEvalSummary,
    exp: Option<SoloEvalSummary>,
    orc: Option<SoloEvalSummary>,
}

#[derive(Parser)]
#[command(name = "labyrinth-solo-az", about = "1P Solo Labyrinth Life sweep & telemetry CLI")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run Phase-0 broad feasibility & exploit sweep across all 7 archetypes x variations.
    Phase0Sweep {
        #[arg(long, default_value = "lllab-data/solo-sweep.sqlite")]
        db: PathBuf,
        #[arg(long, default_value_t = 10)]
        threads: usize,
        #[arg(long, default_value_t = 24)]
        games_per_tier: u32,
        #[arg(long, default_value_t = false)]
        include_exp128: bool,
        #[arg(long, default_value = "phase0")]
        run_prefix: String,
    },
    /// Run Phase-1 calibrated sweep (all 7 archetypes, Rnd/Grd/Clb32/Exp128 + pure rotary metric).
    Phase1Sweep {
        #[arg(long, default_value = "lllab-data/solo-sweep.sqlite")]
        db: PathBuf,
        #[arg(long, default_value_t = 10)]
        threads: usize,
        #[arg(long, default_value_t = 32)]
        games_per_tier: u32,
        #[arg(long, default_value_t = true)]
        include_exp128: bool,
        #[arg(long, default_value_t = false)]
        include_oracle384: bool,
        #[arg(long, default_value = "phase1")]
        run_prefix: String,
    },
    /// Run Phase-1.5 or Wave-2 calibrated sweep + unconfounded 120-card paired CRN ablations.
    Phase15Sweep {
        #[arg(long, default_value = "lllab-data/solo-phase15.sqlite")]
        db: PathBuf,
        #[arg(long, default_value_t = 10)]
        threads: usize,
        #[arg(long, default_value_t = 64)]
        games_per_tier: u32,
        #[arg(long, default_value_t = true)]
        include_exp128: bool,
        #[arg(long, default_value_t = true)]
        include_oracle384: bool,
        #[arg(long, default_value = "phase15")]
        run_prefix: String,
        /// Matrix selector: `phase15`, `wave2` (30-cell), `wave25` (16-cell), `wave3` (28-cell), `wave35` (20-cell), or `wave4` (24-cell breakthrough).
        #[arg(long, default_value = "phase15")]
        matrix: String,
    },
    /// Evaluate an exported `SLZ1` neural checkpoint (`pol` + `az`) + 120-card CRN ablations into SQLite.
    EvalNn {
        #[arg(long)]
        model: PathBuf,
        #[arg(long, default_value = "lllab-data/solo-phase2.sqlite")]
        db: PathBuf,
        #[arg(long, default_value_t = 10)]
        threads: usize,
        #[arg(long, default_value_t = 64)]
        games_per_tier: u32,
        #[arg(long, default_value_t = 64)]
        az_sims: usize,
        #[arg(long, default_value = "phase2")]
        run_prefix: String,
        /// Matrix selector: `wave5-final` (default, 16 solo-v7 Wave-5/5.5 crowned finalists/ladders), `wave35-final`, `wave2-final`, `wave5`, `wave55`, or `phase15`.
        #[arg(long, default_value = "wave5-final")]
        matrix: String,
    },
    /// Generate a stratified Round-00 widened `Ismcts128` + off-policy negative warm-start `.slrb` shard on CPU.
    Warmstart {
        #[arg(long, default_value = "checkpoints/solo-v7/replay-r00.slrb")]
        out: PathBuf,
        #[arg(long, default_value_t = 3200)]
        games: usize,
        #[arg(long, default_value_t = 10)]
        threads: usize,
        #[arg(long, default_value_t = 101)]
        seed_base: u64,
    },
    /// Diagnose an `SLZ1` checkpoint's per-bucket policy accuracy, value calibration, and defeat reasons.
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
    /// Average multiple `SLZ1` checkpoints in f32 into one SWA `.slz` file.
    Swa {
        #[arg(long)]
        out: PathBuf,
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
    /// Train Phase-2 Burn 0.22.1 Metal FP32 -> SLZ1 f16 Solo `AlphaZero` generalist (`--features metal-train`).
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
        init_slz: Option<PathBuf>,
        #[arg(long, default_value_t = 10)]
        threads: usize,
    },
    /// Print top-ranked configs stored in `solo-sweep.sqlite`.
    Summary {
        #[arg(long, default_value = "lllab-data/solo-sweep.sqlite")]
        db: PathBuf,
    },
}

fn eval_tier_parallel(
    cfg: &SoloConfig,
    cards: &std::sync::Arc<[labyrinth_rules::types::CardDef]>,
    tier: SoloAgentTier,
    games: u32,
    run_seed: &str,
) -> Result<SoloEvalSummary> {
    let agent = SoloAgentConfig::for_tier(tier);
    let results: Result<Vec<_>, String> = (0..games)
        .into_par_iter()
        .map(|i| {
            let seed = format!("{run_seed}:{i}");
            let act_seed = 0x517c_c1b7_2722_0a95u64
                .wrapping_add(u64::from(i).wrapping_mul(0x9e37_79b9_7f4a_7c15))
                .wrapping_add(match tier {
                    SoloAgentTier::Random => 1,
                    SoloAgentTier::Greedy => 2,
                    SoloAgentTier::Ismcts32 => 3,
                    SoloAgentTier::Ismcts128 => 4,
                    SoloAgentTier::Oracle128 => 5,
                    SoloAgentTier::NeuralPolicy => 6,
                    SoloAgentTier::AlphaZero => 7,
                    SoloAgentTier::AlphaZeroOracle => 8,
                });
            play_solo_game(&seed, cfg.clone(), cards.clone(), agent, act_seed)
        })
        .collect();
    let results = results.map_err(|e| anyhow::anyhow!("eval error on {}: {e}", cfg.label))?;
    Ok(summarize_results(cfg, tier, &results))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::Phase0Sweep {
            db,
            threads,
            games_per_tier,
            include_exp128,
            run_prefix,
        } => {
            run_sweep(
                db,
                threads,
                games_per_tier,
                include_exp128,
                false,
                run_prefix,
                matrix::build_phase0_matrix(),
                Vec::new(),
                "Phase-0 broad 7-archetype sweep (Rnd/Grd/Clb32)",
            )
            .await?;
        }
        Command::Phase1Sweep {
            db,
            threads,
            games_per_tier,
            include_exp128,
            include_oracle384,
            run_prefix,
        } => {
            run_sweep(
                db,
                threads,
                games_per_tier,
                include_exp128,
                include_oracle384,
                run_prefix,
                matrix::build_phase1_matrix(),
                Vec::new(),
                "Phase-1 calibrated 7-archetype sweep (pure rotary + Gate BFS + 2-turn idle hunger/restless)",
            )
            .await?;
        }
        Command::Phase15Sweep {
            db,
            threads,
            games_per_tier,
            include_exp128,
            include_oracle384,
            run_prefix,
            matrix,
        } => {
            let (cfgs, ablations, notes) = match matrix.as_str() {
                "wave2" => {
                    let (c, a) = matrix::build_wave2_matrix();
                    (
                        c,
                        a,
                        "Wave-2 Top-4 orthogonal CRN screen + Persona identity JSD + 120-card CRN ablations",
                    )
                }
                "wave25" => {
                    let (c, a) = matrix::build_wave25_matrix();
                    (
                        c,
                        a,
                        "Wave-2.5 Top-4 calibration micro-screen (16 finalist/ladder cells + 120-card CRN ablations)",
                    )
                }
                "wave3" => {
                    let (c, a) = matrix::build_wave3_matrix();
                    (
                        c,
                        a,
                        "Wave-3 4-avenue CRN screen (28 cells: On-Maze Rival/Spotlight, Open-Goal Shadow/Cozy, Patron Sightlines, Harmonic Orbit v2 + 28 #dead-cc ablations)",
                    )
                }
                "wave35" => {
                    let (c, a) = matrix::build_wave35_matrix();
                    (
                        c,
                        a,
                        "Wave-3.5 calibration & zero-BFS CRN screen (20 cells: Zero-BFS Auditor's Spotlight, Unified Zero-Burn Shadow Hunt, Anti-Stall Grand Tour, Pure-Geometry Harmonic Orbit + 20 #dead-cc ablations)",
                    )
                }
                "wave4" => {
                    let (c, a) = matrix::build_wave4_matrix();
                    (
                        c,
                        a,
                        "Wave-4 breakthrough & exception-pruning CRN screen (24 cells across 4 champions + 2 Wildcards + 24 #dead-cc + 5 signature ablations)",
                    )
                }
                "wave45" => {
                    let (c, a) = matrix::build_wave45_matrix();
                    (
                        c,
                        a,
                        "Wave-4.5 stacking champions CRN screen (20 cells stacking Panorama+Diva, S3+S2/ClockworkPursue, R3 Moat-Pause, O3 TwinSightline+5/3 + 20 #dead-cc + 4 signature ablations)",
                    )
                }
                "wave5" => {
                    let (c, a) = matrix::build_wave5_matrix();
                    (
                        c,
                        a,
                        "Wave-5 8.00+ Unified BGG CRN screen (21 cells: Progressive Panorama+Diva, S3+S2/S5 Bank-Time Stalker Stun, R4 Burn-2 Moat-Pause, O3 5/3 Zero-Death + O5 Bank-Time Muse + 21 #dead-cc + 5 signature ablations)",
                    )
                }
                "wave55" => {
                    let (c, a) = matrix::build_wave55_matrix();
                    (
                        c,
                        a,
                        "Wave-5.5 Targeted Centering CRN screen (7 cells + 13 ablations: Twin Sightline O5 Muse + Zero-Death Burn-2 d29/d30/d31 & Shadow Hunt S5 1-Visit t11/t12 + Cozy R1 t9-l4)",
                    )
                }
                _ => {
                    let (c, a) = matrix::build_phase15_matrix();
                    (
                        c,
                        a,
                        "Phase-1.5 calibrated 7-archetype sweep + 120-card paired CRN ablations",
                    )
                }
            };
            run_sweep(
                db,
                threads,
                games_per_tier,
                include_exp128,
                include_oracle384,
                run_prefix,
                cfgs,
                ablations,
                notes,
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
            run_eval_nn(model, db, threads, games_per_tier, az_sims, run_prefix, matrix).await?;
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
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let t0 = Instant::now();
            let ws = selfplay::run_warmstart_ismcts128_batch(games, seed_base)?;
            selfplay::save_solo_replay_shard(&ws.samples, &out)?;
            println!(
                "Generated warm-start shard {} ({} games, {} completed, {} samples, {} full, avg {:.1}t, arch wins {:?}) in {:.1}s",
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
            run_diagnose(&model, shard_dir.as_deref(), max_round, games, az_sims)?;
        }
        Command::Swa { out, inputs } => {
            let mut nets = Vec::with_capacity(inputs.len());
            for p in &inputs {
                let bytes = std::fs::read(p)
                    .with_context(|| format!("read SLZ1 {}", p.display()))?;
                nets.push(
                    SoloFastNet::from_bytes(&bytes)
                        .map_err(|e| anyhow::anyhow!("decode {}: {e}", p.display()))?,
                );
            }
            let refs: Vec<&SoloFastNet> = nets.iter().collect();
            let swa = SoloFastNet::average(&refs).map_err(|e| anyhow::anyhow!(e))?;
            let tmp = out.with_extension("slz.tmp");
            std::fs::write(&tmp, swa.to_bytes())?;
            std::fs::rename(&tmp, &out)?;
            println!(
                "Averaged {} SLZ1 checkpoints -> {} ({} bytes)",
                nets.len(),
                out.display(),
                std::fs::metadata(&out)?.len()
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
            init_slz,
            threads,
        } => {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads.max(1))
                .stack_size(8 * 1024 * 1024)
                .build_global()
                .context("configure rayon thread pool")?;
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
                init_slz,
                checkpoint_dir,
                ..trainer::SoloTrainConfig::default()
            };
            cfg.rounds = cfg.rounds.max(1);
            trainer::run_solo_training(&cfg)?;
        }
        Command::Summary { db } => {
            let pool = store::open_solo_db(&db).await?;
            let rows: Vec<SummaryRow> = sqlx::query_as(
                "SELECT c.archetype, c.label, s.total, s.sk, s.dr, s.tn, s.ae,
                        (SELECT win_rate FROM solo_evaluations e
                         WHERE e.run_id = s.run_id AND e.config_id = s.config_id AND e.agent_tier = 'clb32')
                 FROM solo_scores s
                 JOIN solo_configs c ON c.config_id = s.config_id
                 ORDER BY s.total DESC
                 LIMIT 25",
            )
            .fetch_all(&pool)
            .await?;
            for (arch, label, total, sk, dr, tn, ae, w) in rows {
                println!(
                    "{arch:<22} | {label:<36} | Solo={total:>5.1} (SK={sk:>4.1} DR={dr:>4.1} TN={tn:>4.1} AE={ae:>4.1}) | W_clb={:>4.0}%",
                    w * 100.0
                );
            }
            store::checkpoint_and_close(pool).await?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_sweep(
    db: PathBuf,
    threads: usize,
    games_per_tier: u32,
    include_exp128: bool,
    include_oracle384: bool,
    run_prefix: String,
    matrix: Vec<SoloConfig>,
    ablations: Vec<matrix::AblationPair>,
    notes: &str,
) -> Result<()> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .stack_size(8 * 1024 * 1024)
        .build_global()
        .context("configure rayon thread pool")?;

    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    for cfg in &matrix {
        cfg.validate()
            .map_err(|e| anyhow::anyhow!("invalid config {}: {e}", cfg.label))?;
    }
    for abl in &ablations {
        abl.ablated
            .validate()
            .map_err(|e| anyhow::anyhow!("invalid ablation {}: {e}", abl.ablated.label))?;
    }

    let now = Timestamp::now().to_string();
    let run_id = format!("{run_prefix}-{}", Timestamp::now().as_second());
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("HOST"))
        .unwrap_or_else(|_| "unknown".into());
    let pool = store::open_solo_db(&db).await?;
    store::insert_run(
        &pool,
        &run_id,
        &now,
        "feat/labyrinth-solo",
        &host,
        i64::from(games_per_tier),
        notes,
    )
    .await?;

    let t0 = Instant::now();
    println!(
        "=== Labyrinth Solo Sweep | run_id={run_id} | configs={} | ablations={} | games/tier={games_per_tier} | threads={threads} | exp128={include_exp128} | orc384={include_oracle384} ===",
        matrix.len(),
        ablations.len()
    );

    let mut base_evals: HashMap<String, BaseEvalBundle> = HashMap::new();

    for (idx, cfg) in matrix.iter().enumerate() {
        let ct0 = Instant::now();
        store::upsert_config(&pool, cfg).await?;

        let rnd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Random, games_per_tier, "p15")?;
        let grd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Greedy, games_per_tier, "p15")?;
        let mut clb = eval_tier_parallel(cfg, &cards, SoloAgentTier::Ismcts32, games_per_tier, "p15")?;
        let mut exp = if include_exp128 {
            Some(eval_tier_parallel(
                cfg,
                &cards,
                SoloAgentTier::Ismcts128,
                games_per_tier,
                "p15",
            )?)
        } else {
            None
        };
        let orc = if include_oracle384 {
            Some(eval_tier_parallel(
                cfg,
                &cards,
                SoloAgentTier::Oracle128,
                (games_per_tier / 2).max(16),
                "p15",
            )?)
        } else {
            None
        };

        // Measure causal Persona sensitivity (`identity_policy_jsd`) on ALL Persona configs
        // (`Usurper`, `Stalker`, `Patron Taste`, `Orbit Mentor`)!
        let has_persona = cfg.archetype.has_persona();
        let id_jsd = if has_persona {
            let v = measure_identity_policy_jsd(
                cfg,
                &cards,
                SoloAgentConfig::for_tier(SoloAgentTier::Ismcts128),
                24,
                "w2-id",
            )
            .map_err(|e| anyhow::anyhow!("identity JSD error on {}: {e}", cfg.label))?;
            if let Some(ref mut e) = exp {
                e.mode_metrics
                    .insert("identity_policy_jsd".into(), f64::from(v));
            } else {
                clb.mode_metrics
                    .insert("identity_policy_jsd".into(), f64::from(v));
            }
            Some(v)
        } else {
            None
        };

        store::insert_eval(&pool, &run_id, &rnd).await?;
        store::insert_eval(&pool, &run_id, &grd).await?;
        store::insert_eval(&pool, &run_id, &clb).await?;
        if let Some(ref e) = exp {
            store::insert_eval(&pool, &run_id, e).await?;
        }
        if let Some(ref o) = orc {
            store::insert_eval(&pool, &run_id, o).await?;
        }

        let best = exp.as_ref().unwrap_or(&clb);
        let score = compute_solo_score(&rnd, &grd, &clb, exp.as_ref(), orc.as_ref(), &[]);
        store::insert_score(&pool, &run_id, &cfg.config_id(), &score).await?;

        let vlap = best
            .mode_metrics
            .get("victory_lap_frac")
            .copied()
            .unwrap_or(0.0)
            * 100.0;
        let id_str = id_jsd.map_or_else(String::new, |v| format!(" idJSD={v:.3}"));
        println!(
            "[{:>2}/{}] {:<36} | W(r/g/c/e/o)={:>2.0}/{:>2.0}/{:>3.0}/{:>3.0}/{:>3.0}% | stall={:>2.0}% vlap={:>2.0}% | CC={:>2.0}% | T={:>4.1} | Solo={:>5.1}{} | {:.1}s",
            idx + 1,
            matrix.len(),
            cfg.label,
            rnd.win_rate * 100.0,
            grd.win_rate * 100.0,
            clb.win_rate * 100.0,
            exp.as_ref().map_or(-1.0, |e| e.win_rate * 100.0),
            orc.as_ref().map_or(-1.0, |o| o.win_rate * 100.0),
            best.stall_rotary_rate * 100.0,
            vlap,
            best.charm_cmd_pick_rate * 100.0,
            best.avg_turns,
            score.total,
            id_str,
            ct0.elapsed().as_secs_f32()
        );

        base_evals.insert(
            cfg.label.clone(),
            BaseEvalBundle {
                cfg: cfg.clone(),
                rnd,
                grd,
                clb,
                exp,
                orc,
            },
        );
    }

    // ---- Run paired 120-card CRN ablations & update `solo_ablations` + `MN` in `solo_scores` ----
    let mut signals_by_label: HashMap<String, Vec<SoloAblationSignal>> = HashMap::new();
    for (ai, abl) in ablations.iter().enumerate() {
        let ct0 = Instant::now();
        store::upsert_config(&pool, &abl.ablated).await?;
        let eval_tier = if include_exp128 {
            SoloAgentTier::Ismcts128
        } else {
            SoloAgentTier::Ismcts32
        };
        let abl_eval = eval_tier_parallel(&abl.ablated, &cards, eval_tier, games_per_tier, "p15")?;
        store::insert_eval(&pool, &run_id, &abl_eval).await?;

        if let Some(bundle) = base_evals.get(&abl.base_label) {
            let base_ref = bundle.exp.as_ref().unwrap_or(&bundle.clb);
            let win_delta = base_ref.win_rate - abl_eval.win_rate;
            let prog_delta = base_ref.avg_progress_norm - abl_eval.avg_progress_norm;
            let jsd = measure_paired_crn_policy_jsd(
                &bundle.cfg,
                &abl.ablated,
                &cards,
                SoloAgentConfig::for_tier(SoloAgentTier::Ismcts128),
                24,
                "p15-jsd",
            )
            .map_err(|e| anyhow::anyhow!("JSD error on {}: {e}", abl.ablated.label))?;

            store::insert_ablation(
                &pool,
                &run_id,
                &bundle.cfg.config_id(),
                &abl.ablated.config_id(),
                &abl.kind,
                win_delta,
                prog_delta,
                jsd,
                games_per_tier,
            )
            .await?;

            signals_by_label
                .entry(abl.base_label.clone())
                .or_default()
                .push(SoloAblationSignal {
                    kind: abl.kind.clone(),
                    win_delta,
                    prog_delta,
                    play_card_jsd: jsd,
                });

            println!(
                "  [ABL {:>2}/{}] {:<44} | dW={:>+5.1}pp | dP={:>+5.2} | JSD={:.3} | {:.1}s",
                ai + 1,
                ablations.len(),
                abl.ablated.label,
                win_delta * 100.0,
                prog_delta,
                jsd,
                ct0.elapsed().as_secs_f32()
            );
        }
    }

    // Recompute `solo_scores` with measured mean `MN` across ALL ablations and print ranked leaderboard!
    let mut ranked = Vec::new();
    for (lbl, b) in &base_evals {
        let sigs = signals_by_label.get(lbl).map_or(&[][..], Vec::as_slice);
        let score = compute_solo_score(
            &b.rnd,
            &b.grd,
            &b.clb,
            b.exp.as_ref(),
            b.orc.as_ref(),
            sigs,
        );
        if !sigs.is_empty() {
            store::insert_score(&pool, &run_id, &b.cfg.config_id(), &score).await?;
        }
        ranked.push((lbl.clone(), score, b));
    }
    ranked.sort_by(|a, b| b.1.total.total_cmp(&a.1.total));
    if !ranked.is_empty() {
        println!("\n=== Final Audited SoloScore v2 Leaderboard ===");
        for (lbl, sc, b) in &ranked {
            let best = b.exp.as_ref().unwrap_or(&b.clb);
            let gap = (best.win_rate - b.clb.win_rate) * 100.0;
            let orc_w = b.orc.as_ref().map_or(0.0, |o| o.win_rate * 100.0);
            println!(
                "  {:<36} | Solo={:>5.1} (SK={:>4.0} DR={:>4.0} TN={:>4.0} AE={:>4.0} SF={:>4.0} MN={:>4.0}) | Clb={:>4.1}%->Exp={:>4.1}% ({:>+5.1}pp) Orc={:>4.1}% | T={:>4.1} CC={:>2.0}%",
                lbl,
                sc.total,
                sc.sk,
                sc.dr,
                sc.tn,
                sc.ae,
                sc.sf,
                sc.mn,
                b.clb.win_rate * 100.0,
                best.win_rate * 100.0,
                gap,
                orc_w,
                best.avg_turns,
                best.charm_cmd_pick_rate * 100.0,
            );
        }
    }

    store::checkpoint_and_close(pool).await?;
    println!(
        "=== Done in {:.1}s -> {} ===",
        t0.elapsed().as_secs_f32(),
        db.display()
    );
    Ok(())
}

async fn run_eval_nn(
    model_path: PathBuf,
    db: PathBuf,
    threads: usize,
    games_per_tier: u32,
    az_sims: usize,
    run_prefix: String,
    matrix_name: String,
) -> Result<()> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .stack_size(8 * 1024 * 1024)
        .build_global()
        .context("configure rayon thread pool")?;

    let bytes = std::fs::read(&model_path)
        .with_context(|| format!("read SLZ1 model {}", model_path.display()))?;
    let net = SoloFastNet::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("decode SLZ1 {}: {e}", model_path.display()))?;
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;

    let (cfgs, abls) = if matrix_name == "phase15" {
        let (all_cfgs, all_abls) = matrix::build_phase15_matrix();
        let cfgs: Vec<SoloConfig> = all_cfgs
            .into_iter()
            .filter(|c| c.archetype.key() != "ouroboros-hex")
            .collect();
        let abls: Vec<matrix::AblationPair> = all_abls
            .into_iter()
            .filter(|a| !a.base_label.starts_with("ouroboros/"))
            .collect();
        (cfgs, abls)
    } else if matrix_name == "wave3" {
        matrix::build_wave3_matrix()
    } else if matrix_name == "wave35" {
        matrix::build_wave35_matrix()
    } else if matrix_name == "wave4" {
        matrix::build_wave4_matrix()
    } else if matrix_name == "wave45" {
        matrix::build_wave45_matrix()
    } else if matrix_name == "wave5" {
        matrix::build_wave5_matrix()
    } else if matrix_name == "wave55" {
        matrix::build_wave55_matrix()
    } else if matrix_name == "wave35-final" {
        matrix::build_wave35_final_matrix()
    } else if matrix_name == "wave2-final" {
        matrix::build_wave2_final_matrix()
    } else {
        matrix::build_wave5_final_matrix()
    };

    let now = Timestamp::now().to_string();
    let run_id = format!("{run_prefix}-{}", Timestamp::now().as_second());
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("HOST"))
        .unwrap_or_else(|_| "unknown".into());
    let pool = store::open_solo_db(&db).await?;
    let notes = format!(
        "Phase-2 Neural Eval ({}) | pol (0 sims) + az ({az_sims} sims) + Rnd/Grd/Clb32 + 120-card CRN ablations",
        model_path.display()
    );
    store::insert_run(
        &pool,
        &run_id,
        &now,
        "feat/labyrinth-solo",
        &host,
        i64::from(games_per_tier),
        &notes,
    )
    .await?;

    let t0 = Instant::now();
    println!(
        "=== Labyrinth Solo Phase-2 Neural Eval | model={} | configs={} | ablations={} | games={games_per_tier} | az_sims={az_sims} ===",
        model_path.display(),
        cfgs.len(),
        abls.len()
    );

    let eval_net_tier =
        |cfg: &SoloConfig, tier: SoloAgentTier, search_cfg: SoloGumbelConfig, n_games: u32| -> Result<SoloEvalSummary> {
            let results: Result<Vec<_>, String> = (0..n_games)
                .into_par_iter()
                .map(|i| {
                    let seed = format!("p2:{i}");
                    let act_seed = 0x717C_C1B7_2722_0A95u64
                        .wrapping_add(u64::from(i).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                        .wrapping_add(u64::from(search_cfg.sims as u32));
                    play_solo_game_with_net(
                        &seed,
                        cfg.clone(),
                        cards.clone(),
                        &net,
                        search_cfg,
                        act_seed,
                    )
                })
                .collect();
            let results = results.map_err(|e| anyhow::anyhow!("nn eval error on {}: {e}", cfg.label))?;
            Ok(summarize_results(cfg, tier, &results))
        };

    let orc_games = (games_per_tier / 2).max(24).min(games_per_tier);
    let mut base_evals: HashMap<String, BaseEvalBundle> = HashMap::new();
    for (idx, cfg) in cfgs.iter().enumerate() {
        let ct0 = Instant::now();
        store::upsert_config(&pool, cfg).await?;
        let rnd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Random, games_per_tier, "p2")?;
        let grd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Greedy, games_per_tier, "p2")?;
        let clb = eval_tier_parallel(cfg, &cards, SoloAgentTier::Ismcts32, games_per_tier, "p2")?;
        let pol = eval_net_tier(
            cfg,
            SoloAgentTier::NeuralPolicy,
            SoloGumbelConfig::policy_only(),
            games_per_tier,
        )?;
        let mut az = eval_net_tier(
            cfg,
            SoloAgentTier::AlphaZero,
            SoloGumbelConfig::eval_az(az_sims),
            games_per_tier,
        )?;
        // Matched-budget perfect-information Oracle (`az_sims`, oracle=true) for true SF agency!
        let az_orc = eval_net_tier(
            cfg,
            SoloAgentTier::AlphaZeroOracle,
            SoloGumbelConfig::eval_az_oracle(az_sims),
            orc_games,
        )?;

        // Measure neural Persona causal responsiveness (`identity_policy_jsd`) on ALL Persona configs!
        let has_persona = cfg.archetype.has_persona();
        let id_jsd = if has_persona {
            let v = measure_identity_policy_jsd_with_net(
                cfg,
                &cards,
                &net,
                SoloGumbelConfig::eval_az(32),
                24,
                "p2-id",
            )
            .map_err(|e| anyhow::anyhow!("nn identity JSD error on {}: {e}", cfg.label))?;
            az.mode_metrics
                .insert("identity_policy_jsd".into(), f64::from(v));
            Some(v)
        } else {
            None
        };

        store::insert_eval(&pool, &run_id, &rnd).await?;
        store::insert_eval(&pool, &run_id, &grd).await?;
        store::insert_eval(&pool, &run_id, &clb).await?;
        store::insert_eval(&pool, &run_id, &pol).await?;
        store::insert_eval(&pool, &run_id, &az).await?;
        store::insert_eval(&pool, &run_id, &az_orc).await?;

        let score = compute_solo_score(&rnd, &grd, &clb, Some(&az), Some(&az_orc), &[]);
        store::insert_score(&pool, &run_id, &cfg.config_id(), &score).await?;

        let id_str = id_jsd.map_or_else(String::new, |v| format!(" idJSD={v:.3}"));
        println!(
            "[{:>2}/{}] {:<40} | W(c32/pol/az/orc)={:>3.0}/{:>3.0}/{:>3.0}/{:>3.0}% | stall={:>2.0}% | CC={:>2.0}% | T={:>4.1} | Solo={:>5.1}{} | {:.1}s",
            idx + 1,
            cfgs.len(),
            cfg.label,
            clb.win_rate * 100.0,
            pol.win_rate * 100.0,
            az.win_rate * 100.0,
            az_orc.win_rate * 100.0,
            az.stall_rotary_rate * 100.0,
            az.charm_cmd_pick_rate * 100.0,
            az.avg_turns,
            score.total,
            id_str,
            ct0.elapsed().as_secs_f32()
        );

        base_evals.insert(
            cfg.label.clone(),
            BaseEvalBundle {
                cfg: cfg.clone(),
                rnd,
                grd,
                clb,
                exp: Some(az),
                orc: Some(az_orc),
            },
        );
    }

    let mut signals_by_label: HashMap<String, Vec<SoloAblationSignal>> = HashMap::new();
    for (ai, abl) in abls.iter().enumerate() {
        let ct0 = Instant::now();
        store::upsert_config(&pool, &abl.ablated).await?;
        let abl_eval = eval_net_tier(
            &abl.ablated,
            SoloAgentTier::AlphaZero,
            SoloGumbelConfig::eval_az(az_sims),
            games_per_tier,
        )?;
        store::insert_eval(&pool, &run_id, &abl_eval).await?;

        if let Some(bundle) = base_evals.get(&abl.base_label)
            && let Some(ref base_az) = bundle.exp
        {
            let win_delta = base_az.win_rate - abl_eval.win_rate;
            let prog_delta = base_az.avg_progress_norm - abl_eval.avg_progress_norm;
            let jsd = measure_paired_crn_policy_jsd_with_net(
                &bundle.cfg,
                &abl.ablated,
                &cards,
                &net,
                SoloGumbelConfig::eval_az(32),
                24,
                "p2-jsd",
            )
            .map_err(|e| anyhow::anyhow!("nn JSD error on {}: {e}", abl.ablated.label))?;

            store::insert_ablation(
                &pool,
                &run_id,
                &bundle.cfg.config_id(),
                &abl.ablated.config_id(),
                &abl.kind,
                win_delta,
                prog_delta,
                jsd,
                games_per_tier,
            )
            .await?;

            signals_by_label
                .entry(abl.base_label.clone())
                .or_default()
                .push(SoloAblationSignal {
                    kind: abl.kind.clone(),
                    win_delta,
                    prog_delta,
                    play_card_jsd: jsd,
                });

            println!(
                "  [NN-ABL {:>2}/{}] {:<44} | dW={:>+5.1}pp | dP={:>+5.2} | JSD={:.3} | {:.1}s",
                ai + 1,
                abls.len(),
                abl.ablated.label,
                win_delta * 100.0,
                prog_delta,
                jsd,
                ct0.elapsed().as_secs_f32()
            );
        }
    }

    let mut ranked = Vec::new();
    for (lbl, b) in &base_evals {
        let sigs = signals_by_label.get(lbl).map_or(&[][..], Vec::as_slice);
        let score = compute_solo_score(
            &b.rnd,
            &b.grd,
            &b.clb,
            b.exp.as_ref(),
            b.orc.as_ref(),
            sigs,
        );
        if !sigs.is_empty() {
            store::insert_score(&pool, &run_id, &b.cfg.config_id(), &score).await?;
        }
        ranked.push((lbl.clone(), score, b));
    }
    ranked.sort_by(|a, b| b.1.total.total_cmp(&a.1.total));
    if !ranked.is_empty() {
        println!("\n=== Final Neural SoloScore v2 Leaderboard ===");
        for (lbl, sc, b) in &ranked {
            let best = b.exp.as_ref().unwrap_or(&b.clb);
            let gap = (best.win_rate - b.clb.win_rate) * 100.0;
            let orc_w = b.orc.as_ref().map_or(0.0, |o| o.win_rate * 100.0);
            println!(
                "  {:<40} | Solo={:>5.1} (SK={:>4.0} DR={:>4.0} TN={:>4.0} AE={:>4.0} SF={:>4.0} MN={:>4.0}) | Clb={:>4.1}%->AZ={:>4.1}% ({:>+5.1}pp) Orc={:>4.1}% | T={:>4.1} CC={:>2.0}%",
                lbl,
                sc.total,
                sc.sk,
                sc.dr,
                sc.tn,
                sc.ae,
                sc.sf,
                sc.mn,
                b.clb.win_rate * 100.0,
                best.win_rate * 100.0,
                gap,
                orc_w,
                best.avg_turns,
                best.charm_cmd_pick_rate * 100.0,
            );
        }
    }

    store::checkpoint_and_close(pool).await?;
    println!(
        "=== Neural Eval Done in {:.1}s -> {} ===",
        t0.elapsed().as_secs_f32(),
        db.display()
    );
    Ok(())
}

fn run_diagnose(
    model_path: &std::path::Path,
    shard_dir: Option<&std::path::Path>,
    max_round: usize,
    games: u32,
    az_sims: usize,
) -> Result<()> {
    let bytes = std::fs::read(model_path)?;
    let net = SoloFastNet::from_bytes(&bytes).map_err(|e| anyhow::anyhow!(e))?;
    if let Some(sdir) = shard_dir {
        let samples = selfplay::load_solo_replay_shards(sdir, max_round, 500_000)?;
        let mut small_n = 0u32;
        let mut small_top1 = 0u32;
        let mut small_ce = 0.0f64;
        let mut large_n = 0u32;
        let mut large_top1 = 0u32;
        let mut large_top3 = 0u32;
        let mut large_ce = 0.0f64;
        let mut z_mse = 0.0f64;
        let mut brier = 0.0f64;
        let mut mean_pwin = 0.0f64;
        let mut mean_win = 0.0f64;

        let step = (samples.len() / 2000).max(1);
        let mut probed = 0u32;
        let mut arch_sm = [(0u32, 0u32, 0.0f64); 4];
        let mut arch_lg = [(0u32, 0u32, 0u32, 0.0f64); 4];
        let mut arch_val = [(0u32, 0.0f64, 0.0f64, 0.0f64); 4];
        let mut phase_stats: std::collections::BTreeMap<(u8, u8), (u32, u32, u32, f64)> =
            std::collections::BTreeMap::new();
        for s in samples.iter().step_by(step) {
            let ev = net.evaluate_with_logits(&s.input_feat, &s.action_feats);
            let k = s.action_feats.len();
            let ai = usize::from(s.archetype_idx).min(3);
            if s.policy_weight > 0.5 && k > 0 {
                let target_arg = s
                    .policy_target
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map_or(0, |(i, _)| i);
                let mut pred_order: Vec<usize> = (0..k).collect();
                pred_order.sort_by(|&a, &b| ev.priors[b].total_cmp(&ev.priors[a]));
                let ce: f64 = s
                    .policy_target
                    .iter()
                    .zip(&ev.priors)
                    .map(|(&t, &p)| -f64::from(t) * f64::from(p.max(1e-8)).ln())
                    .sum();
                let act_tag = (0..32u8)
                    .find(|&idx| s.action_feats[0][usize::from(idx)] > 0.5)
                    .unwrap_or(99);
                let pe = phase_stats.entry((s.archetype_idx, act_tag)).or_insert((0, 0, 0, 0.0));
                pe.0 += 1;
                if pred_order[0] == target_arg {
                    pe.1 += 1;
                }
                if pred_order.iter().take(3).any(|&i| i == target_arg) {
                    pe.2 += 1;
                }
                pe.3 += ce;
                if k <= 8 {
                    small_n += 1;
                    arch_sm[ai].0 += 1;
                    if pred_order[0] == target_arg {
                        small_top1 += 1;
                        arch_sm[ai].1 += 1;
                    }
                    small_ce += ce;
                    arch_sm[ai].2 += ce;
                } else {
                    large_n += 1;
                    arch_lg[ai].0 += 1;
                    if pred_order[0] == target_arg {
                        large_top1 += 1;
                        arch_lg[ai].1 += 1;
                    }
                    if pred_order.iter().take(3).any(|&i| i == target_arg) {
                        large_top3 += 1;
                        arch_lg[ai].2 += 1;
                    }
                    large_ce += ce;
                    arch_lg[ai].3 += ce;
                }
            }
            z_mse += f64::from((ev.val_z - s.z_target).powi(2));
            let br_i = f64::from((ev.val_pwin - s.win_target).powi(2));
            brier += br_i;
            mean_pwin += f64::from(ev.val_pwin);
            mean_win += f64::from(s.win_target);
            arch_val[ai].0 += 1;
            arch_val[ai].1 += br_i;
            arch_val[ai].2 += f64::from(ev.val_pwin);
            arch_val[ai].3 += f64::from(s.win_target);
            probed += 1;
        }
        let pd = f64::from(probed.max(1));
        println!(
            "=== Diagnose {} on {} ({probed} probed of {} samples) ===",
            model_path.display(),
            sdir.display(),
            samples.len()
        );
        println!(
            "Small K<=8 (n={small_n}): top1={:.1}% ce={:.3} | Large K>8 (n={large_n}): top1={:.1}% top3={:.1}% ce={:.3}",
            100.0 * f64::from(small_top1) / f64::from(small_n.max(1)),
            small_ce / f64::from(small_n.max(1)),
            100.0 * f64::from(large_top1) / f64::from(large_n.max(1)),
            100.0 * f64::from(large_top3) / f64::from(large_n.max(1)),
            large_ce / f64::from(large_n.max(1)),
        );
        println!(
            "Value: z_mse={:.4} brier={:.4} mean_pwin={:.3} vs true_win={:.3}",
            z_mse / pd,
            brier / pd,
            mean_pwin / pd,
            mean_win / pd
        );
        for ai in 0..4usize {
            let (sn, st1, sce) = arch_sm[ai];
            let (ln, lt1, lt3, lce) = arch_lg[ai];
            let (vn, vbr, vpw, vtw) = arch_val[ai];
            println!(
                "  [arch={:<13}] Sm(n={sn:>3}): top1={:>5.1}% ce={:.2} | Lg(n={ln:>3}): top1={:>5.1}% top3={:>5.1}% ce={:.2} | Br={:.4} p={:.2}/w={:.2}",
                selfplay::SOLO_V7_ARCHETYPE_NAMES[ai],
                100.0 * f64::from(st1) / f64::from(sn.max(1)),
                sce / f64::from(sn.max(1)),
                100.0 * f64::from(lt1) / f64::from(ln.max(1)),
                100.0 * f64::from(lt3) / f64::from(ln.max(1)),
                lce / f64::from(ln.max(1)),
                vbr / f64::from(vn.max(1)),
                vpw / f64::from(vn.max(1)),
                vtw / f64::from(vn.max(1)),
            );
        }
        for (&(ai, tag), &(cnt, t1, t3, ce)) in &phase_stats {
            if ai == 2 && cnt >= 5 {
                println!(
                    "    [patron tag={tag:>2}] n={cnt:>3} top1={:>5.1}% top3={:>5.1}% ce={:.3}",
                    100.0 * f64::from(t1) / f64::from(cnt),
                    100.0 * f64::from(t3) / f64::from(cnt),
                    ce / f64::from(cnt),
                );
            }
        }
    } else {
        println!(
            "=== Diagnose {} (games={games}, az_sims={az_sims}) ===",
            model_path.display()
        );
    }

    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    let mut mean_w = 0.0f64;
    let search_cfg = if az_sims > 0 {
        SoloGumbelConfig::eval_az(az_sims)
    } else {
        SoloGumbelConfig::policy_only()
    };
    let tier = if az_sims > 0 {
        SoloAgentTier::AlphaZero
    } else {
        SoloAgentTier::NeuralPolicy
    };
    let tag = if az_sims > 0 {
        format!("AZ({az_sims})")
    } else {
        "Pol   ".to_string()
    };
    for (ai, cfg) in selfplay::solo_v7_eval_configs() {
        let res: Result<Vec<_>, String> = (0..games)
            .into_par_iter()
            .map(|i| {
                play_solo_game_with_net(
                    &format!("diag:{ai}:{i}"),
                    cfg.clone(),
                    cards.clone(),
                    &net,
                    search_cfg,
                    0x9001_u64.wrapping_add(u64::from(i) * 97 + u64::from(ai) * 17),
                )
            })
            .collect();
        let res = res.map_err(|e| anyhow::anyhow!(e))?;
        let sum = summarize_results(&cfg, tier, &res);
        mean_w += f64::from(sum.win_rate);
        println!(
            "  {tag} {:<14} | W={:>4.0}% prog={:.2} T={:>4.1} stall={:>3.0}% rot={:>3.0}% CC={:>3.0}% defeats={:?}",
            selfplay::SOLO_V7_ARCHETYPE_NAMES[ai as usize],
            sum.win_rate * 100.0,
            sum.avg_progress_norm,
            sum.avg_turns,
            sum.stall_rotary_rate * 100.0,
            sum.pure_rotary_rate * 100.0,
            sum.charm_cmd_pick_rate * 100.0,
            sum.defeat_reasons
        );
    }
    println!(
        "  >>> Mean {tag} win across 4 solo-v6 finalists: {:.1}%",
        100.0 * mean_w / selfplay::SOLO_V7_ARCHETYPE_COUNT as f64
    );
    Ok(())
}
