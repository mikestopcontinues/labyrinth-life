//! Batch-0 anchor & champion seeding wave for fresh `bayes-explore` SQLite databases.

use super::deepen_merge::{PersistedCellEvalState, replace_high_observation};
use super::eval_cell::{
    EvalStageParams, EvaluatedCellRecord, evaluate_cell_high, evaluate_cell_screen,
};
use super::snapshot::archive_screen_rows;
use super::space::cell_to_solo_config;
use super::space_map::{
    crowned_v7_anchor_configs, solo_config_to_cell, wave6_champion_seed_configs,
};
use super::status::BayesStatusSnapshot;
use super::sweep_reload::SweepReloadState;
use super::{BayesExploreArgs, emit_status};
use anyhow::{Context, Result};
use lablife_lab::surrogate::{
    MultiModeCellId, MultiModeFactorSpace, MultiModeObservation, MultiModeSurrogateConfig,
    fit_multi_mode_surrogate,
};
use lablife_rules::types::CardDef;
use lablife_solo_ai::SoloFastNet;
use lablife_store::solo::{SoloEvalRow, SoloSqliteWriter};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_batch0_anchors(
    args: &BayesExploreArgs,
    run_id: &str,
    engine_mode: &str,
    deck_mode_str: &str,
    host: &str,
    iter: &mut usize,
    space: &MultiModeFactorSpace,
    sur_cfg: &MultiModeSurrogateConfig,
    sweep_state: &SweepReloadState,
    writer: &SoloSqliteWriter,
    canonical_cards: Option<&Arc<[CardDef]>>,
    net: Option<&SoloFastNet>,
    screen_archives: &mut HashMap<String, Vec<SoloEvalRow>>,
    persisted_states: &mut HashMap<String, PersistedCellEvalState>,
    observations: &mut Vec<MultiModeObservation>,
    records: &mut HashMap<MultiModeCellId, EvaluatedCellRecord>,
    stop_flag: &AtomicBool,
    stopped_by_signal: &mut bool,
) -> Result<Option<BayesStatusSnapshot>> {
    if !observations.is_empty()
        || (!args.seed_anchors && !args.seed_champions)
        || stop_flag.load(Ordering::SeqCst)
    {
        return Ok(None);
    }
    let mut seed_cfgs = Vec::new();
    if args.seed_anchors {
        seed_cfgs.extend(crowned_v7_anchor_configs());
    }
    if args.seed_champions {
        seed_cfgs.extend(wave6_champion_seed_configs());
    }
    let mut seen_cells = HashSet::new();
    let mut anchor_cells: Vec<MultiModeCellId> = seed_cfgs
        .into_iter()
        .filter_map(|c| solo_config_to_cell(space, &c))
        .filter(|cell| seen_cells.insert(*cell))
        .collect();
    if let Some(ref mask) = sweep_state.active_mask {
        anchor_cells.retain(|c| mask.is_cell_active(*c));
    }
    if anchor_cells.is_empty() {
        tracing::info!(
            "Skipping Batch-0 anchors: active sweep mask excludes all seed anchor cells"
        );
        return Ok(None);
    }

    *iter += 1;
    let cur_iter = *iter;
    let bt0 = Instant::now();
    for cell in anchor_cells {
        if stop_flag.load(Ordering::SeqCst) {
            *stopped_by_signal = true;
            break;
        }
        let screen_params = EvalStageParams {
            run_id,
            games: args.screen_games,
            az_sims: args.az_sims,
            oracle_games: args.oracle_games,
            base_mp_bgg: args.base_mp_bgg,
            solo_voter_share: args.solo_voter_share,
        };
        let scr = evaluate_cell_screen(space, cell, canonical_cards, &screen_params)?;
        let arch = archive_screen_rows(&scr.eval_rows);
        writer
            .upsert_cell_atomic(&scr.config_row, &scr.eval_rows, &scr.score_row, &[])
            .await?;
        screen_archives.insert(scr.config_row.config_id.clone(), arch.clone());
        println!(
            "  [ANCH-SCR b{cur_iter}] {:<52} | S={:5.1} | BGG={:.3}",
            scr.record.label, scr.record.score, scr.record.audience.solo_bgg
        );
        observations.push(scr.observation);
        records.insert(scr.record.cell, scr.record);

        if stop_flag.load(Ordering::SeqCst) {
            *stopped_by_signal = true;
            break;
        }
        let high_params = EvalStageParams {
            run_id,
            games: args.promote_games,
            az_sims: args.az_sims,
            oracle_games: args.oracle_games,
            base_mp_bgg: args.base_mp_bgg,
            solo_voter_share: args.solo_voter_share,
        };
        let cfg = cell_to_solo_config(space, cell)?;
        let hi = evaluate_cell_high(space, cell, canonical_cards, net, &arch, &high_params)?;
        writer
            .upsert_cell_atomic(
                &hi.config_row,
                &hi.eval_rows,
                &hi.score_row,
                &hi.ablation_rows,
            )
            .await?;
        persisted_states
            .entry(hi.config_row.config_id.clone())
            .or_default()
            .record_outcome(&cfg, &hi.eval_rows, &hi.ablation_rows)?;
        println!(
            "  [ANCH-HI  b{cur_iter}] {:<52} | S={:5.1} | BGG={:.3} | abls={}",
            hi.record.label,
            hi.record.score,
            hi.record.audience.solo_bgg,
            hi.ablation_rows.len()
        );
        replace_high_observation(observations, hi.observation);
        records.insert(hi.record.cell, hi.record);
    }

    let updated_surrogate = fit_multi_mode_surrogate(space, observations, sur_cfg)
        .context("fit multi-mode solo surrogate after Batch-0 anchors")?;
    let state_label = if *stopped_by_signal {
        "stopped"
    } else {
        "running"
    };
    let st = emit_status(
        args,
        run_id,
        state_label,
        engine_mode,
        deck_mode_str,
        host,
        cur_iter,
        sweep_state,
        space,
        &updated_surrogate,
        records,
    )?;
    println!(
        "=== Batch-0 Anchors (iter {cur_iter}) done in {:.1}s | records={} | pareto={} (HV={:.3}) ===",
        bt0.elapsed().as_secs_f32(),
        records.len(),
        st.pareto_frontier.len(),
        st.pareto_hypervolume
    );
    Ok(Some(st))
}
