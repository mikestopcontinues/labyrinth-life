mod matrix;
mod store;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use jiff::Timestamp;
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::default_canonical_deck;
use labyrinth_solo::config::SoloConfig;
use labyrinth_solo_ai::{
    compute_solo_score, play_solo_game, summarize_results, SoloAgentConfig, SoloAgentTier,
    SoloEvalSummary,
};
use rayon::prelude::*;
use std::path::PathBuf;
use std::time::Instant;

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
                    SoloAgentTier::Oracle384 => 5,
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
                "Phase-1 calibrated 7-archetype sweep (pure rotary + Gate BFS + 2-turn idle hunger/restless)",
            )
            .await?;
        }
        Command::Summary { db } => {
            let pool = store::open_solo_db(&db).await?;
            let rows: Vec<(String, String, f64, f64, f64, f64, f64, f64)> = sqlx::query_as(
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
    notes: &str,
) -> Result<()> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .build_global()
        .context("configure rayon thread pool")?;

    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    for cfg in &matrix {
        cfg.validate()
            .map_err(|e| anyhow::anyhow!("invalid config {}: {e}", cfg.label))?;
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
        "=== Labyrinth Solo Sweep | run_id={run_id} | configs={} | games/tier={games_per_tier} | threads={threads} | exp128={include_exp128} | orc384={include_oracle384} ===",
        matrix.len()
    );

    for (idx, cfg) in matrix.iter().enumerate() {
        let ct0 = Instant::now();
        store::upsert_config(&pool, cfg).await?;

        let rnd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Random, games_per_tier, "p1")?;
        let grd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Greedy, games_per_tier, "p1")?;
        let clb = eval_tier_parallel(cfg, &cards, SoloAgentTier::Ismcts32, games_per_tier, "p1")?;
        let exp = if include_exp128 {
            Some(eval_tier_parallel(
                cfg,
                &cards,
                SoloAgentTier::Ismcts128,
                games_per_tier,
                "p1",
            )?)
        } else {
            None
        };
        let orc = if include_oracle384 {
            Some(eval_tier_parallel(
                cfg,
                &cards,
                SoloAgentTier::Oracle384,
                (games_per_tier / 2).max(8),
                "p1",
            )?)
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
        let score = compute_solo_score(&rnd, &grd, &clb, exp.as_ref(), None);
        store::insert_score(&pool, &run_id, &cfg.config_id(), &score).await?;

        println!(
            "[{:>2}/{}] {:<36} | W(r/g/c/e)={:>3.0}/{:>3.0}/{:>3.0}/{:>3.0}% | rot={:>3.0}% | CC={:>3.0}% | T={:>4.1} | Solo={:>5.1} | {:.1}s",
            idx + 1,
            matrix.len(),
            cfg.label,
            rnd.win_rate * 100.0,
            grd.win_rate * 100.0,
            clb.win_rate * 100.0,
            exp.as_ref().map_or(-1.0, |e| e.win_rate * 100.0),
            best.pure_rotary_rate * 100.0,
            best.charm_cmd_pick_rate * 100.0,
            best.avg_turns,
            score.total,
            ct0.elapsed().as_secs_f32()
        );
    }

    store::checkpoint_and_close(pool).await?;
    println!(
        "=== Done in {:.1}s -> {} ===",
        t0.elapsed().as_secs_f32(),
        db.display()
    );
    Ok(())
}
