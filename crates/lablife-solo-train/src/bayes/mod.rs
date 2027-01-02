//! Continuous multi-rung solo deepening explorer (`lablife-solo-az bayes-explore`).
//!
//! 100% CPU/Rayon (never acquires `GpuLease`):
//! - Stage A (`EvalFidelity::Screen`): strictly `(Rnd, Grd, Clb32)` scored via
//!   `compute_solo_screen_score` (no weak 0-sim `Pol` inversion).
//! - Stage B (`EvalFidelity::High`): `Exp128` + `Orc128` by default (OOD-free), or explicit
//!   `--model <path>` for neural `AZ` + `Oracle`, plus namespaced paired-CRN ablations (`MN`).
//! - Phase 2 (Continuous Deepening): once active masked cells reach `promote_games`, keeps
//!   deepening along a doubling seed ladder (`96 -> 192 -> 384 -> 768`, `orc128` `64 -> 128 ->
//!   256 -> 512`) using disjoint CRN seed slices and exact sufficient-statistic merging.

mod anchors;
mod deepen;
mod deepen_merge;
mod deepen_select;
#[cfg(test)]
mod deepen_tests;
mod eval_cell;
mod provenance_guard;
mod snapshot;
mod space;
mod space_map;
mod status;
mod sweep_reload;
#[cfg(test)]
mod sweep_tests;
#[cfg(test)]
mod tests;

pub use deepen_merge::DEFAULT_MAX_CELL_GAMES;
pub use eval_cell::{
    DEFAULT_SOLO_VOTER_SHARE, evaluate_audience_bundle, to_config_row, to_eval_row, to_score_row,
};
use space::{build_solo_multi_mode_space, cell_to_solo_config};
pub use space_map::signature_ablations_for;
pub use status::BayesStatusSnapshot;

use crate::deck_mode::{SoloDeckMode, build_canonical_cards};
use crate::provenance::compute_file_sha256;
use anchors::run_batch0_anchors;
use anyhow::{Context, Result};
use deepen::deepen_cell_high;
use deepen_merge::{PersistedCellEvalState, load_persisted_eval_states, replace_high_observation};
use deepen_select::{DeepenBatchConfig, select_deepen_batch};
use eval_cell::{EvalStageParams, EvaluatedCellRecord, evaluate_cell_high, evaluate_cell_screen};
use lablife_audience::solo_space::solo_wave6_default_sampler_config;
use lablife_lab::surrogate::{
    MultiModeBatchConfig, MultiModeCellId, MultiModeFactorSpace, MultiModeObservation,
    MultiModeSamplerConfig, MultiModeSurrogate, MultiModeSurrogateConfig, fit_multi_mode_surrogate,
    select_multi_mode_batch_masked,
};
use lablife_solo_ai::SoloFastNet;
use lablife_store::solo::{SoloEvalRow, SoloSqliteReader, SoloSqliteWriter};
use provenance_guard::resolve_and_verify_run;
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
    pub max_cell_games: u32,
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
            max_cell_games: DEFAULT_MAX_CELL_GAMES,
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
        if self.max_cell_games < self.promote_games {
            anyhow::bail!(
                "--max-cell-games ({}) must be >= --promote-games ({})",
                self.max_cell_games,
                self.promote_games
            );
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

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_status(
    args: &BayesExploreArgs,
    run_id: &str,
    state: &str,
    engine_mode: &str,
    deck_mode: &str,
    host: &str,
    iteration: usize,
    sweep_state: &SweepReloadState,
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    records: &HashMap<MultiModeCellId, EvaluatedCellRecord>,
) -> Result<BayesStatusSnapshot> {
    let effective_max =
        sweep_state.effective_max_cell_games(args.max_cell_games, args.promote_games);
    let ctx = status::StatusWriteCtx {
        db_path: &args.db,
        run_id,
        state,
        engine_mode,
        deck_mode,
        host,
        iteration,
        base_mp_bgg: args.base_mp_bgg,
        solo_voter_share: args.solo_voter_share,
        active_mask: sweep_state.active_mask.as_ref(),
        config_updated_at: sweep_state.config_updated_at.as_deref(),
        warning: sweep_state.warning.as_deref(),
        promote_games: args.promote_games,
        max_cell_games: SweepReloadState::wire_max_cell_games(effective_max),
    };
    status::write_status_snapshot(&ctx, space, surrogate, records)
}

/// Runs the resumable continuous multi-rung cross-mode solo Bayesian explorer (CPU/Rayon only).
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
    let is_neural = net.is_some();
    let engine_mode = if is_neural { "neural" } else { "heuristic" };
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
    let (snapshot, existing_runs) = {
        let mut conn = writer.pool().acquire().await?;
        let snap = SoloSqliteReader::read_dataset_snapshot(&mut conn).await?;
        let runs = SoloSqliteReader::read_runs(&mut conn).await?;
        (snap, runs)
    };
    let (run_id, run_meta, notes) = resolve_and_verify_run(
        &args,
        snapshot.run.as_ref(),
        &existing_runs,
        engine_mode,
        deck_mode_str,
        model_sha256,
        space.enumerate_coherent_cells().len(),
    )?;
    let (mut observations, mut records): (
        Vec<MultiModeObservation>,
        HashMap<MultiModeCellId, EvaluatedCellRecord>,
    ) = reconstruct_from_snapshot(
        &space,
        &snapshot.configs,
        &snapshot.evals,
        args.base_mp_bgg,
        args.solo_voter_share,
    )?;
    let mut persisted_states: HashMap<String, PersistedCellEvalState> =
        load_persisted_eval_states(&snapshot)?;
    writer
        .insert_run(&run_id, &run_meta, i64::from(args.promote_games), &notes)
        .await?;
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
        max_cell_games = args.max_cell_games,
        "Starting cross-mode solo bayes-explore"
    );

    let sur_cfg = MultiModeSurrogateConfig::default();
    let mut stopped_by_signal = false;
    let mut last_status = run_batch0_anchors(
        &args,
        &run_id,
        engine_mode,
        deck_mode_str,
        &run_meta.host,
        &mut iter,
        &space,
        &sur_cfg,
        &sweep_state,
        &writer,
        canonical_cards.as_ref(),
        net.as_ref(),
        &mut screen_archives,
        &mut persisted_states,
        &mut observations,
        &mut records,
        stop_flag,
        &mut stopped_by_signal,
    )
    .await?;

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
        let eff_max = sweep_state.effective_max_cell_games(args.max_cell_games, args.promote_games);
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
                last_status = Some(emit_status(
                    &args,
                    &run_id,
                    "stopped",
                    engine_mode,
                    deck_mode_str,
                    &run_meta.host,
                    iter,
                    &sweep_state,
                    &space,
                    &updated,
                    &records,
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

        let high_params = EvalStageParams {
            run_id: &run_id,
            games: args.promote_games,
            az_sims: args.az_sims,
            oracle_games: args.oracle_games,
            base_mp_bgg: args.base_mp_bgg,
            solo_voter_share: args.solo_voter_share,
        };
        for cell in promo_batch.promote_cells {
            if stop_flag.load(Ordering::SeqCst) {
                stopped_by_signal = true;
                break;
            }
            did_work = true;
            let cfg = cell_to_solo_config(&space, cell)?;
            let cfg_id = cfg.config_id();
            let arch = screen_archives.get(&cfg_id).map_or(&[][..], Vec::as_slice);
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
            persisted_states.entry(cfg_id).or_default().record_outcome(
                &cfg,
                &out.eval_rows,
                &out.ablation_rows,
            )?;
            println!(
                "  [HI  b{next_iter}] {:<58} | S={:5.1} | BGG={:.3} | abls={}",
                out.record.label,
                out.record.score,
                out.record.audience.solo_bgg,
                out.ablation_rows.len()
            );
            replace_high_observation(&mut observations, out.observation);
            records.insert(out.record.cell, out.record);
        }

        let mut replan = false;
        if !did_work && !stop_flag.load(Ordering::SeqCst) {
            let deepen_cfg = DeepenBatchConfig {
                budget: sweep_state.sampler.promote_budget,
                promote_games: args.promote_games,
                max_cell_games: eff_max,
                frontier_alpha: sweep_state.sampler.frontier_alpha,
                seed: batch_cfg.seed,
                is_neural,
            };
            let deepen_batch = select_deepen_batch(
                &space,
                &post_screen_surrogate,
                &records,
                &persisted_states,
                sweep_state.active_mask.as_ref(),
                &deepen_cfg,
            )
            .context("select continuous deepening solo batch")?;
            for (cell, target_games) in deepen_batch {
                if stop_flag.load(Ordering::SeqCst) {
                    stopped_by_signal = true;
                    break;
                }
                let prev_mask = sweep_state.active_mask.clone();
                let prev_max = sweep_state.max_cell_games;
                sweep_state.reload(&space);
                if sweep_state.active_mask != prev_mask || sweep_state.max_cell_games != prev_max {
                    tracing::info!(
                        iteration = next_iter,
                        "Sweep config mask or maxCellGames changed mid-deepening; breaking early to re-plan"
                    );
                    replan = true;
                    break;
                }
                let cfg = cell_to_solo_config(&space, cell)?;
                let cfg_id = cfg.config_id();
                let prev_state = persisted_states.get(&cfg_id).with_context(|| {
                    format!(
                        "selected deepen cell `{}` ({cfg_id}) missing from persisted_states",
                        cfg.label
                    )
                })?;
                did_work = true;
                let out = deepen_cell_high(
                    &space,
                    cell,
                    target_games,
                    canonical_cards.as_ref(),
                    net.as_ref(),
                    prev_state,
                    &high_params,
                )?;
                let co = out.cell_outcome;
                writer
                    .upsert_cell_atomic(
                        &co.config_row,
                        &co.eval_rows,
                        &co.score_row,
                        &co.ablation_rows,
                    )
                    .await?;
                persisted_states.entry(cfg_id).or_default().record_outcome(
                    &cfg,
                    &co.eval_rows,
                    &co.ablation_rows,
                )?;
                println!(
                    "  [DEEP b{next_iter}] {:<48} | {}->{}g (+{}/o+{}) | S={:5.1}±{:.2} | BGG={:.3}",
                    co.record.label,
                    out.prev_primary_games,
                    out.next_primary_games,
                    out.delta_primary_games,
                    out.delta_oracle_games,
                    co.record.score,
                    co.observation.score_se,
                    co.record.audience.solo_bgg
                );
                replace_high_observation(&mut observations, co.observation);
                records.insert(co.record.cell, co.record);
            }
        }

        if stopped_by_signal {
            break;
        }
        // If mask changed before cell 0 ran, re-plan immediately instead of entering idle wait;
        // if earlier cells already committed, record iter/status below before next iteration reloads.
        if replan && !did_work {
            continue;
        }
        if !did_work {
            if args.batches == 0 && sweep_state.active_mask.is_some() {
                last_status = Some(emit_status(
                    &args,
                    &run_id,
                    "idle",
                    engine_mode,
                    deck_mode_str,
                    &run_meta.host,
                    iter,
                    &sweep_state,
                    &space,
                    &post_screen_surrogate,
                    &records,
                )?);
                if sweep_state.sampler.promote_budget == 0 {
                    tracing::info!(
                        iteration = iter,
                        path = %sweep_state.path.display(),
                        "Deepening paused: promote_budget is 0; waiting for sweep config update or shutdown"
                    );
                } else {
                    tracing::info!(
                        iteration = iter,
                        max_cell_games = SweepReloadState::wire_max_cell_games(eff_max),
                        active_grid_size = sweep_state.active_mask.as_ref().map_or(
                            0,
                            lablife_lab::surrogate::MultiModeActiveMask::active_cell_count,
                        ),
                        path = %sweep_state.path.display(),
                        "All active masked solo cells reached max_cell_games; waiting for sweep config update or shutdown"
                    );
                }
                if sweep_state.wait_for_change_or_stop(stop_flag, Duration::from_secs(2)) {
                    continue;
                }
                stopped_by_signal = true;
                break;
            }
            tracing::info!(
                iteration = iter,
                max_cell_games = SweepReloadState::wire_max_cell_games(eff_max),
                "All active solo cells reached max_cell_games"
            );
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
        let st = emit_status(
            &args,
            &run_id,
            state_label,
            engine_mode,
            deck_mode_str,
            &run_meta.host,
            iter,
            &sweep_state,
            &space,
            &updated_surrogate,
            &records,
        )?;
        println!(
            "=== Bayes Batch {iter} done in {:.1}s | records={} | deepened={} | pareto={} (HV={:.3}) ===",
            bt0.elapsed().as_secs_f32(),
            records.len(),
            st.deepened_cells,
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
        last_status = Some(emit_status(
            &args,
            &run_id,
            final_state,
            engine_mode,
            deck_mode_str,
            &run_meta.host,
            iter,
            &sweep_state,
            &space,
            &final_surrogate,
            &records,
        )?);
    }

    writer.close(true).await;
    Ok(last_status)
}
