//! Unified 2-stage multi-fidelity Cross-Mode Solo Bayesian Explorer (`lablife-solo-az bayes-explore`).
//!
//! 100% CPU/Rayon (never acquires `GpuLease`):
//! - Stage A (`EvalFidelity::Screen`): `Rnd` + `Grd` + `Clb32` + optional `Pol` prior.
//! - Stage B (`EvalFidelity::High`): promotes acquisition-ranked cells to `AZ` + `Oracle`
//!   (or `Exp128` + `Orc128` without `--model`) plus paired-CRN ablations (`MN`).
//! - Persists atomically via `SoloSqliteWriter::upsert_cell_atomic`, resumes cleanly from
//!   `SoloSqliteReader::read_dataset_snapshot`, and writes `solo-bayes-status.json` each batch.

mod eval_cell;
mod snapshot;
mod space;
mod space_map;
mod status;
#[cfg(test)]
mod tests;

use space::build_solo_multi_mode_space;
pub use status::BayesStatusSnapshot;

use anyhow::{Context, Result};
use eval_cell::{
    DEFAULT_SOLO_VOTER_SHARE, EvalStageParams, evaluate_cell_high, evaluate_cell_screen,
};
use lablife_core::DeckGenerationConfig;
use lablife_lab::surrogate::{
    MultiModeBatchConfig, MultiModeSurrogateConfig, fit_multi_mode_surrogate,
    select_multi_mode_batch,
};
use lablife_rules::types::default_canonical_deck;
use lablife_solo_ai::SoloFastNet;
use lablife_store::io::RunMetadata;
use lablife_store::solo::{SoloSqliteReader, SoloSqliteWriter};
use snapshot::reconstruct_from_snapshot;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// CLI parameters for `lablife-solo-az bayes-explore`.
#[derive(Debug, Clone)]
pub struct BayesExploreArgs {
    pub db: PathBuf,
    pub model: Option<PathBuf>,
    pub threads: usize,
    pub batches: usize,
    pub screen_budget: usize,
    pub promote_budget: usize,
    pub screen_games: u32,
    pub promote_games: u32,
    pub az_sims: usize,
    pub oracle_games: u32,
    pub frontier_alpha: f64,
    pub min_per_mode_screen: usize,
    pub min_pairs_per_mode: usize,
    pub base_mp_bgg: f64,
    pub solo_voter_share: f64,
    pub seed: u64,
}

impl BayesExploreArgs {
    #[must_use]
    pub fn with_defaults(db: PathBuf, model: Option<PathBuf>) -> Self {
        Self {
            db,
            model,
            threads: 6,
            batches: 0,
            screen_budget: 8,
            promote_budget: 2,
            screen_games: 24,
            promote_games: 64,
            az_sims: 64,
            oracle_games: 32,
            frontier_alpha: 0.70,
            min_per_mode_screen: 2,
            min_pairs_per_mode: 2,
            base_mp_bgg: 7.40,
            solo_voter_share: DEFAULT_SOLO_VOTER_SHARE,
            seed: 2026,
        }
    }
}

/// Runs the resumable 2-stage multi-fidelity cross-mode solo Bayesian explorer (CPU/Rayon only).
pub async fn run_bayes_explore(
    args: BayesExploreArgs,
    stop_flag: &AtomicBool,
) -> Result<Option<BayesStatusSnapshot>> {
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(args.threads.max(1))
        .stack_size(8 * 1024 * 1024)
        .build_global();

    let net = if let Some(ref mp) = args.model {
        let bytes =
            std::fs::read(mp).with_context(|| format!("read LLNN model {}", mp.display()))?;
        let decoded = SoloFastNet::from_bytes(&bytes)
            .map_err(|e| anyhow::anyhow!("decode LLNN {}: {e}", mp.display()))?;
        Some(decoded)
    } else {
        None
    };

    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("canonical deck error: {e}"))?;
    let space = build_solo_multi_mode_space()?;
    let writer = SoloSqliteWriter::open(&args.db).await?;

    let snapshot = {
        let mut conn = writer.pool().acquire().await?;
        SoloSqliteReader::read_dataset_snapshot(&mut conn).await?
    };

    // Reuse existing `bayes-explore` run_id on resume so `read_dataset_snapshot` keeps seeing
    // all previously screened & promoted cells across restarts.
    let run_meta = RunMetadata::capture(
        "lablife-solo-az bayes-explore",
        &format!(
            "modes=4;cells={};alpha={:.2};screen={}/{};promote={}/{};az_sims={}",
            space.enumerate_coherent_cells().len(),
            args.frontier_alpha,
            args.screen_budget,
            args.screen_games,
            args.promote_budget,
            args.promote_games,
            args.az_sims
        ),
        None,
        Some(args.seed.to_string()),
    );
    let run_id = snapshot
        .run
        .as_ref()
        .map(|r| r.run_id.clone())
        .filter(|id| id.starts_with("bayes-explore"))
        .unwrap_or_else(|| format!("bayes-explore-{}", run_meta.run_id));
    let notes = format!(
        "Cross-Mode Solo Bayes Explorer | model={} | cells={} | screen={}x{} | promote={}x{} | az_sims={}",
        args.model
            .as_ref()
            .map_or("none(heuristic)", |p| p.to_str().unwrap_or("custom")),
        space.enumerate_coherent_cells().len(),
        args.screen_budget,
        args.screen_games,
        args.promote_budget,
        args.promote_games,
        args.az_sims
    );
    writer
        .insert_run(&run_id, &run_meta, i64::from(args.promote_games), &notes)
        .await?;

    let (mut observations, mut records) = reconstruct_from_snapshot(
        &space,
        &snapshot.configs,
        &snapshot.evals,
        args.base_mp_bgg,
        args.solo_voter_share,
    )?;
    tracing::info!(
        run_id = %run_id,
        db = %args.db.display(),
        total_cells = space.enumerate_coherent_cells().len(),
        resumed_obs = observations.len(),
        resumed_records = records.len(),
        "Starting cross-mode solo bayes-explore"
    );

    let sur_cfg = MultiModeSurrogateConfig::default();
    let mut last_status: Option<BayesStatusSnapshot> = None;
    let mut iter = 0usize;

    loop {
        if stop_flag.load(Ordering::SeqCst) {
            tracing::info!(
                iteration = iter,
                "Shutdown requested before next bayes-explore batch"
            );
            break;
        }
        if args.batches > 0 && iter >= args.batches {
            break;
        }
        iter += 1;
        let bt0 = Instant::now();

        let surrogate = fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
            .context("fit multi-mode solo surrogate")?;
        let batch_cfg = MultiModeBatchConfig {
            screen_budget: args.screen_budget,
            promote_budget: args.promote_budget,
            min_per_mode_screen: args.min_per_mode_screen,
            min_pairs_per_mode: args.min_pairs_per_mode,
            frontier_alpha: args.frontier_alpha,
            ucb_beta: 1.0,
            seed: args.seed.wrapping_add(iter as u64),
        };
        let screen_batch = select_multi_mode_batch(&space, &surrogate, &batch_cfg)
            .context("select multi-mode solo screen batch")?;
        let mut did_work = false;

        for cell in screen_batch.screen_cells {
            if stop_flag.load(Ordering::SeqCst) {
                break;
            }
            did_work = true;
            let screen_params = EvalStageParams {
                run_id: &run_id,
                games: args.screen_games,
                az_sims: args.az_sims,
                oracle_games: args.oracle_games,
                base_mp_bgg: args.base_mp_bgg,
                solo_voter_share: args.solo_voter_share,
            };
            let out = evaluate_cell_screen(&space, cell, &cards, net.as_ref(), &screen_params)?;
            writer
                .upsert_cell_atomic(&out.config_row, &out.eval_rows, &out.score_row, &[])
                .await?;
            println!(
                "  [SCR b{iter}] {:<58} | S={:5.1} | BGG={:.3}",
                out.record.label, out.record.score, out.record.audience.solo_bgg
            );
            observations.push(out.observation);
            records.insert(out.record.cell, out.record);
        }

        // Re-fit after Stage A so even Batch 1 immediately promotes top screened cells to High.
        let post_screen_surrogate = fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
            .context("refit multi-mode solo surrogate after screen stage")?;
        let promo_batch = select_multi_mode_batch(&space, &post_screen_surrogate, &batch_cfg)
            .context("select multi-mode solo promote batch")?;

        for cell in promo_batch.promote_cells {
            if stop_flag.load(Ordering::SeqCst) {
                break;
            }
            did_work = true;
            let high_params = EvalStageParams {
                run_id: &run_id,
                games: args.promote_games,
                az_sims: args.az_sims,
                oracle_games: args.oracle_games,
                base_mp_bgg: args.base_mp_bgg,
                solo_voter_share: args.solo_voter_share,
            };
            let out = evaluate_cell_high(&space, cell, &cards, net.as_ref(), &high_params)?;
            for abl_cfg in &out.ablation_config_rows {
                writer.upsert_config(abl_cfg).await?;
            }
            writer
                .upsert_cell_atomic(
                    &out.config_row,
                    &out.eval_rows,
                    &out.score_row,
                    &out.ablation_rows,
                )
                .await?;
            println!(
                "  [HI  b{iter}] {:<58} | S={:5.1} | BGG={:.3} | abls={}",
                out.record.label,
                out.record.score,
                out.record.audience.solo_bgg,
                out.ablation_rows.len()
            );
            observations.push(out.observation);
            records.insert(out.record.cell, out.record);
        }

        if !did_work {
            tracing::info!(iteration = iter, "All coherent solo cells evaluated");
            break;
        }

        let updated_surrogate = fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
            .context("refit multi-mode solo surrogate after batch")?;
        let status_ctx = status::StatusWriteCtx {
            db_path: &args.db,
            run_id: &run_id,
            iteration: iter,
            base_mp_bgg: args.base_mp_bgg,
            solo_voter_share: args.solo_voter_share,
        };
        let st = status::write_status_snapshot(&status_ctx, &space, &updated_surrogate, &records)?;
        println!(
            "=== Bayes Batch {iter} done in {:.1}s | records={} | pareto={} (HV={:.3}) ===",
            bt0.elapsed().as_secs_f32(),
            records.len(),
            st.pareto_frontier.len(),
            st.pareto_hypervolume
        );
        last_status = Some(st);
    }

    writer.close(true).await;
    Ok(last_status)
}
