//! Unified 2-stage multi-fidelity Cross-Mode Solo Bayesian Explorer (`lablife-solo-az bayes-explore`).
//!
//! 100% CPU/Rayon (never acquires `GpuLease`):
//! - Stage A (`EvalFidelity::Screen`): strictly `(Rnd, Grd, Clb32)` scored via
//!   `compute_solo_screen_score` (no weak 0-sim `Pol` inversion).
//! - Stage B (`EvalFidelity::High`): `Exp128` + `Orc128` by default (OOD-free), or explicit
//!   `--model <path>` for neural `AZ` + `Oracle`, plus namespaced paired-CRN ablations (`MN`).
//! - Seeds a Batch-0 anchor & control wave (7 in-grid configs) on fresh DBs, persists atomically
//!   via `SoloSqliteWriter::upsert_cell_atomic`, resumes cleanly with monotonic `iteration` and
//!   exact `screen_*` score reconstruction, hot-reloads `solo-sweep-config.json` each batch, and
//!   writes `<db-stem>-status.json` each batch.

mod eval_cell;
mod snapshot;
mod space;
mod space_map;
mod status;
mod sweep_reload;
#[cfg(test)]
mod sweep_tests;
#[cfg(test)]
mod tests;

pub use eval_cell::{
    DEFAULT_SOLO_VOTER_SHARE, evaluate_audience_bundle, to_config_row, to_eval_row, to_score_row,
};
use space::{build_solo_multi_mode_space, cell_to_solo_config};
use space_map::{crowned_v7_anchor_configs, solo_config_to_cell};
pub use space_map::{signature_ablations_for, wave6_champion_seed_configs};
pub use status::BayesStatusSnapshot;

use crate::deck_mode::{SoloDeckMode, build_canonical_cards};
use crate::provenance::{capture_run_metadata_exact, compute_file_sha256};
use anyhow::{Context, Result};
use eval_cell::{EvalStageParams, evaluate_cell_high, evaluate_cell_screen};
use lablife_audience::solo_space::solo_wave6_default_sampler_config;
use lablife_lab::surrogate::{
    MultiModeBatchConfig, MultiModeCellId, MultiModeSamplerConfig, MultiModeSurrogateConfig,
    fit_multi_mode_surrogate, select_multi_mode_batch_masked,
};
use lablife_solo_ai::SoloFastNet;
use lablife_store::solo::{SoloEvalRow, SoloSqliteReader, SoloSqliteWriter};
use snapshot::{archive_screen_rows, archive_screen_rows_from_dataset, reconstruct_from_snapshot};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use sweep_reload::{SweepReloadState, sweep_config_path_for_db};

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
    pub deck_mode: SoloDeckMode,
    pub seed_anchors: bool,
    pub seed_champions: bool,
    pub sweep_config: Option<PathBuf>,
}

impl BayesExploreArgs {
    #[must_use]
    pub fn with_defaults(db: PathBuf, model: Option<PathBuf>) -> Self {
        let d = solo_wave6_default_sampler_config();
        Self {
            db,
            model,
            threads: 6,
            batches: 0,
            screen_budget: d.screen_budget,
            promote_budget: d.promote_budget,
            screen_games: 32,
            promote_games: 96,
            az_sims: 128,
            oracle_games: 64,
            frontier_alpha: d.frontier_alpha,
            min_per_mode_screen: d.min_per_mode_screen,
            min_pairs_per_mode: 3,
            base_mp_bgg: 7.40,
            solo_voter_share: DEFAULT_SOLO_VOTER_SHARE,
            seed: 2026,
            deck_mode: SoloDeckMode::Canonical,
            seed_anchors: true,
            seed_champions: false,
            sweep_config: None,
        }
    }

    fn validate(&self) -> Result<()> {
        if self.screen_games == 0 {
            anyhow::bail!("--screen-games must be > 0");
        }
        if self.promote_games == 0 {
            anyhow::bail!("--promote-games must be > 0");
        }
        if self.oracle_games == 0 {
            anyhow::bail!("--oracle-games must be > 0");
        }
        if self.model.is_some() && self.az_sims == 0 {
            anyhow::bail!("--az-sims must be > 0 when --model is provided");
        }
        Ok(())
    }
}

/// Runs the resumable 2-stage multi-fidelity cross-mode solo Bayesian explorer (CPU/Rayon only).
pub async fn run_bayes_explore(
    args: BayesExploreArgs,
    stop_flag: &AtomicBool,
) -> Result<Option<BayesStatusSnapshot>> {
    args.validate()?;
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(args.threads.max(1))
        .stack_size(8 * 1024 * 1024)
        .build_global();

    let (net, model_sha256) = if let Some(ref mp) = args.model {
        let sha = compute_file_sha256(mp)?;
        let bytes =
            std::fs::read(mp).with_context(|| format!("read LLNN model {}", mp.display()))?;
        let decoded = SoloFastNet::from_bytes(&bytes)
            .map_err(|e| anyhow::anyhow!("decode LLNN {}: {e}", mp.display()))?;
        (Some(decoded), Some(sha))
    } else {
        (None, None)
    };
    let engine_mode = if net.is_some() { "neural" } else { "heuristic" };
    let deck_mode_str = args.deck_mode.as_str();

    let canonical_cards = build_canonical_cards(args.deck_mode)?;
    let space = build_solo_multi_mode_space()?;
    let cli_sampler = MultiModeSamplerConfig {
        screen_budget: args.screen_budget,
        promote_budget: args.promote_budget,
        min_per_mode_screen: args.min_per_mode_screen,
        frontier_alpha: args.frontier_alpha,
    };
    let sweep_cfg_path = args
        .sweep_config
        .clone()
        .unwrap_or_else(|| sweep_config_path_for_db(&args.db));
    let mut sweep_state = SweepReloadState::new(sweep_cfg_path, cli_sampler);
    sweep_state.reload(&space);
    sweep_state.ensure_valid_initial_load()?;

    let writer = SoloSqliteWriter::open(&args.db).await?;

    let snapshot = {
        let mut conn = writer.pool().acquire().await?;
        SoloSqliteReader::read_dataset_snapshot(&mut conn).await?
    };

    // Reuse existing `bayes-explore` run_id on resume so `read_dataset_snapshot` keeps seeing
    // all previously screened & promoted cells across restarts.
    let run_meta = capture_run_metadata_exact(
        format!("lablife-solo-az bayes-explore --deck-mode {deck_mode_str}"),
        &format!(
            "engine={engine_mode};deck={deck_mode_str};modes=4;cells={};alpha={:.2};screen={}/{};promote={}/{};oracle={};az_sims={}",
            space.enumerate_coherent_cells().len(),
            args.frontier_alpha,
            args.screen_budget,
            args.screen_games,
            args.promote_budget,
            args.promote_games,
            args.oracle_games,
            args.az_sims
        ),
        model_sha256,
        Some(args.seed.to_string()),
    );
    let run_id = snapshot
        .run
        .as_ref()
        .map(|r| r.run_id.clone())
        .filter(|id| id.starts_with("bayes-explore"))
        .unwrap_or_else(|| format!("bayes-explore-{}", run_meta.run_id));
    let notes = format!(
        "Cross-Mode Solo Bayes Explorer | engine={engine_mode} | deck={deck_mode_str} | model={} | cells={} | screen={}x{} | promote={}x{} | oracle={} | az_sims={}",
        args.model
            .as_ref()
            .map_or("none(heuristic)", |p| p.to_str().unwrap_or("custom")),
        space.enumerate_coherent_cells().len(),
        args.screen_budget,
        args.screen_games,
        args.promote_budget,
        args.promote_games,
        args.oracle_games,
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
    let mut screen_archives: HashMap<String, Vec<SoloEvalRow>> = HashMap::new();
    for cfg_row in &snapshot.configs {
        if !cfg_row.is_control {
            let arch =
                archive_screen_rows_from_dataset(&run_id, &snapshot.evals, &cfg_row.config_id);
            if !arch.is_empty() {
                screen_archives.insert(cfg_row.config_id.clone(), arch);
            }
        }
    }

    let mut iter = status::read_existing_status(&args.db)
        .filter(|st| st.run_id == run_id)
        .map_or(0usize, |st| st.iteration);

    tracing::info!(
        run_id = %run_id,
        engine_mode,
        db = %args.db.display(),
        total_cells = space.enumerate_coherent_cells().len(),
        resumed_obs = observations.len(),
        resumed_records = records.len(),
        resumed_iter = iter,
        "Starting cross-mode solo bayes-explore"
    );

    let sur_cfg = MultiModeSurrogateConfig::default();
    let mut last_status: Option<BayesStatusSnapshot> = None;
    let mut stopped_by_signal = false;

    // Batch-0 anchor & control wave on fresh DBs (prevents cold-start corner bias and mode starvation).
    if observations.is_empty()
        && (args.seed_anchors || args.seed_champions)
        && !stop_flag.load(Ordering::SeqCst)
    {
        let mut seed_cfgs = Vec::new();
        if args.seed_anchors {
            seed_cfgs.extend(crowned_v7_anchor_configs());
        }
        if args.seed_champions {
            seed_cfgs.extend(wave6_champion_seed_configs());
        }
        let mut seen_cells = std::collections::HashSet::new();
        let mut anchor_cells: Vec<MultiModeCellId> = seed_cfgs
            .into_iter()
            .filter_map(|c| solo_config_to_cell(&space, &c))
            .filter(|cell| seen_cells.insert(*cell))
            .collect();
        if let Some(ref mask) = sweep_state.active_mask {
            anchor_cells.retain(|c| mask.is_cell_active(*c));
        }
        if anchor_cells.is_empty() {
            tracing::info!(
                "Skipping Batch-0 anchors: active sweep mask excludes all seed anchor cells"
            );
        } else {
            iter += 1;
            let bt0 = Instant::now();
            for cell in anchor_cells {
                if stop_flag.load(Ordering::SeqCst) {
                    stopped_by_signal = true;
                    break;
                }
                let screen_params = EvalStageParams {
                    run_id: &run_id,
                    games: args.screen_games,
                    az_sims: args.az_sims,
                    oracle_games: args.oracle_games,
                    base_mp_bgg: args.base_mp_bgg,
                    solo_voter_share: args.solo_voter_share,
                };
                let scr =
                    evaluate_cell_screen(&space, cell, canonical_cards.as_ref(), &screen_params)?;
                let arch = archive_screen_rows(&scr.eval_rows);
                writer
                    .upsert_cell_atomic(&scr.config_row, &scr.eval_rows, &scr.score_row, &[])
                    .await?;
                screen_archives.insert(scr.config_row.config_id.clone(), arch.clone());
                println!(
                    "  [ANCH-SCR b{iter}] {:<52} | S={:5.1} | BGG={:.3}",
                    scr.record.label, scr.record.score, scr.record.audience.solo_bgg
                );
                observations.push(scr.observation);
                records.insert(scr.record.cell, scr.record);

                if stop_flag.load(Ordering::SeqCst) {
                    stopped_by_signal = true;
                    break;
                }
                let high_params = EvalStageParams {
                    run_id: &run_id,
                    games: args.promote_games,
                    az_sims: args.az_sims,
                    oracle_games: args.oracle_games,
                    base_mp_bgg: args.base_mp_bgg,
                    solo_voter_share: args.solo_voter_share,
                };
                let hi = evaluate_cell_high(
                    &space,
                    cell,
                    canonical_cards.as_ref(),
                    net.as_ref(),
                    &arch,
                    &high_params,
                )?;
                writer
                    .upsert_cell_atomic(
                        &hi.config_row,
                        &hi.eval_rows,
                        &hi.score_row,
                        &hi.ablation_rows,
                    )
                    .await?;
                println!(
                    "  [ANCH-HI  b{iter}] {:<52} | S={:5.1} | BGG={:.3} | abls={}",
                    hi.record.label,
                    hi.record.score,
                    hi.record.audience.solo_bgg,
                    hi.ablation_rows.len()
                );
                observations.push(hi.observation);
                records.insert(hi.record.cell, hi.record);
            }

            let updated_surrogate = fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
                .context("fit multi-mode solo surrogate after Batch-0 anchors")?;
            let state_label = if stopped_by_signal {
                "stopped"
            } else {
                "running"
            };
            let status_ctx = status::StatusWriteCtx {
                db_path: &args.db,
                run_id: &run_id,
                state: state_label,
                engine_mode,
                deck_mode: deck_mode_str,
                host: &run_meta.host,
                iteration: iter,
                base_mp_bgg: args.base_mp_bgg,
                solo_voter_share: args.solo_voter_share,
                active_mask: sweep_state.active_mask.as_ref(),
                config_updated_at: sweep_state.config_updated_at.as_deref(),
                warning: sweep_state.warning.as_deref(),
            };
            let st =
                status::write_status_snapshot(&status_ctx, &space, &updated_surrogate, &records)?;
            println!(
                "=== Batch-0 Anchors (iter {iter}) done in {:.1}s | records={} | pareto={} (HV={:.3}) ===",
                bt0.elapsed().as_secs_f32(),
                records.len(),
                st.pareto_frontier.len(),
                st.pareto_hypervolume
            );
            last_status = Some(st);
        }
    }

    let mut adaptive_batches_done = 0usize;
    loop {
        if stop_flag.load(Ordering::SeqCst) {
            stopped_by_signal = true;
            tracing::info!(iteration = iter, "Shutdown requested; stopping cleanly");
            break;
        }
        if args.batches > 0 && adaptive_batches_done >= args.batches {
            break;
        }
        let bt0 = Instant::now();
        sweep_state.reload(&space);
        let surrogate = fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
            .context("fit multi-mode solo surrogate")?;
        let batch_cfg = MultiModeBatchConfig {
            screen_budget: sweep_state.sampler.screen_budget,
            promote_budget: sweep_state.sampler.promote_budget,
            min_per_mode_screen: sweep_state.sampler.min_per_mode_screen,
            min_pairs_per_mode: args.min_pairs_per_mode,
            frontier_alpha: sweep_state.sampler.frontier_alpha,
            ucb_beta: 1.0,
            seed: args.seed.wrapping_add((iter + 1) as u64),
        };
        let screen_batch = select_multi_mode_batch_masked(
            &space,
            &surrogate,
            &batch_cfg,
            sweep_state.active_mask.as_ref(),
        )
        .context("select multi-mode solo screen batch")?;
        let mut did_work = false;
        let had_screen_cells = !screen_batch.screen_cells.is_empty();
        let next_iter = iter + 1;

        for cell in screen_batch.screen_cells {
            if stop_flag.load(Ordering::SeqCst) {
                stopped_by_signal = true;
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
            let out = evaluate_cell_screen(&space, cell, canonical_cards.as_ref(), &screen_params)?;
            let arch = archive_screen_rows(&out.eval_rows);
            writer
                .upsert_cell_atomic(&out.config_row, &out.eval_rows, &out.score_row, &[])
                .await?;
            screen_archives.insert(out.config_row.config_id.clone(), arch);
            println!(
                "  [SCR b{next_iter}] {:<58} | S={:5.1} | BGG={:.3}",
                out.record.label, out.record.score, out.record.audience.solo_bgg
            );
            observations.push(out.observation);
            records.insert(out.record.cell, out.record);
        }

        if stop_flag.load(Ordering::SeqCst) {
            stopped_by_signal = true;
            if did_work {
                iter = next_iter;
                let updated = fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
                    .context("refit multi-mode solo surrogate before shutdown")?;
                let ctx = status::StatusWriteCtx {
                    db_path: &args.db,
                    run_id: &run_id,
                    state: "stopped",
                    engine_mode,
                    deck_mode: deck_mode_str,
                    host: &run_meta.host,
                    iteration: iter,
                    base_mp_bgg: args.base_mp_bgg,
                    solo_voter_share: args.solo_voter_share,
                    active_mask: sweep_state.active_mask.as_ref(),
                    config_updated_at: sweep_state.config_updated_at.as_deref(),
                    warning: sweep_state.warning.as_deref(),
                };
                last_status = Some(status::write_status_snapshot(
                    &ctx, &space, &updated, &records,
                )?);
            }
            tracing::info!(
                iteration = iter,
                "Shutdown requested mid-batch; stopping cleanly"
            );
            break;
        }

        let post_screen_surrogate = if had_screen_cells {
            fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
                .context("refit multi-mode solo surrogate after screen stage")?
        } else {
            surrogate
        };
        let promo_batch = select_multi_mode_batch_masked(
            &space,
            &post_screen_surrogate,
            &batch_cfg,
            sweep_state.active_mask.as_ref(),
        )
        .context("select multi-mode solo promote batch")?;

        for cell in promo_batch.promote_cells {
            if stop_flag.load(Ordering::SeqCst) {
                stopped_by_signal = true;
                break;
            }
            did_work = true;
            let cfg_id = cell_to_solo_config(&space, cell)?.config_id();
            let arch = screen_archives.get(&cfg_id).map_or(&[][..], Vec::as_slice);
            let high_params = EvalStageParams {
                run_id: &run_id,
                games: args.promote_games,
                az_sims: args.az_sims,
                oracle_games: args.oracle_games,
                base_mp_bgg: args.base_mp_bgg,
                solo_voter_share: args.solo_voter_share,
            };
            let out = evaluate_cell_high(
                &space,
                cell,
                canonical_cards.as_ref(),
                net.as_ref(),
                arch,
                &high_params,
            )?;
            writer
                .upsert_cell_atomic(
                    &out.config_row,
                    &out.eval_rows,
                    &out.score_row,
                    &out.ablation_rows,
                )
                .await?;
            println!(
                "  [HI  b{next_iter}] {:<58} | S={:5.1} | BGG={:.3} | abls={}",
                out.record.label,
                out.record.score,
                out.record.audience.solo_bgg,
                out.ablation_rows.len()
            );
            observations.push(out.observation);
            records.insert(out.record.cell, out.record);
        }

        if stopped_by_signal {
            break;
        }
        if !did_work {
            if args.batches == 0 && sweep_state.active_mask.is_some() {
                let idle_ctx = status::StatusWriteCtx {
                    db_path: &args.db,
                    run_id: &run_id,
                    state: "idle",
                    engine_mode,
                    deck_mode: deck_mode_str,
                    host: &run_meta.host,
                    iteration: iter,
                    base_mp_bgg: args.base_mp_bgg,
                    solo_voter_share: args.solo_voter_share,
                    active_mask: sweep_state.active_mask.as_ref(),
                    config_updated_at: sweep_state.config_updated_at.as_deref(),
                    warning: sweep_state.warning.as_deref(),
                };
                last_status = Some(status::write_status_snapshot(
                    &idle_ctx,
                    &space,
                    &post_screen_surrogate,
                    &records,
                )?);
                tracing::info!(
                    iteration = iter,
                    active_grid_size = sweep_state
                        .active_mask
                        .as_ref()
                        .map_or(0, lablife_lab::surrogate::MultiModeActiveMask::active_cell_count),
                    path = %sweep_state.path.display(),
                    "All active masked solo cells evaluated; waiting for sweep config update or shutdown"
                );
                if sweep_state.wait_for_change_or_stop(stop_flag, Duration::from_secs(2)) {
                    continue;
                }
                stopped_by_signal = true;
                break;
            }
            tracing::info!(iteration = iter, "All active solo cells evaluated");
            break;
        }
        iter = next_iter;
        adaptive_batches_done += 1;

        let updated_surrogate = fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
            .context("refit multi-mode solo surrogate after batch")?;
        let state_label = if stopped_by_signal {
            "stopped"
        } else {
            "running"
        };
        let status_ctx = status::StatusWriteCtx {
            db_path: &args.db,
            run_id: &run_id,
            state: state_label,
            engine_mode,
            deck_mode: deck_mode_str,
            host: &run_meta.host,
            iteration: iter,
            base_mp_bgg: args.base_mp_bgg,
            solo_voter_share: args.solo_voter_share,
            active_mask: sweep_state.active_mask.as_ref(),
            config_updated_at: sweep_state.config_updated_at.as_deref(),
            warning: sweep_state.warning.as_deref(),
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

    if !observations.is_empty() {
        let final_state = if stopped_by_signal {
            "stopped"
        } else {
            "completed"
        };
        let final_surrogate = fit_multi_mode_surrogate(&space, &observations, &sur_cfg)
            .context("final multi-mode solo surrogate fit")?;
        let final_ctx = status::StatusWriteCtx {
            db_path: &args.db,
            run_id: &run_id,
            state: final_state,
            engine_mode,
            deck_mode: deck_mode_str,
            host: &run_meta.host,
            iteration: iter,
            base_mp_bgg: args.base_mp_bgg,
            solo_voter_share: args.solo_voter_share,
            active_mask: sweep_state.active_mask.as_ref(),
            config_updated_at: sweep_state.config_updated_at.as_deref(),
            warning: sweep_state.warning.as_deref(),
        };
        last_status = Some(status::write_status_snapshot(
            &final_ctx,
            &space,
            &final_surrogate,
            &records,
        )?);
    }

    writer.close(true).await;
    Ok(last_status)
}
