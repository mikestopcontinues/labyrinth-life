use super::canaries::evaluate_canaries;
use super::snapshot_bgg::run_stage4_and_stage5;
use super::snapshot_mc::run_stage3_mc;
use super::snapshot_plan::build_snapshot_plan;
use super::snapshot_pool::build_active_pool;
use super::snapshot_rows::{build_config_rows, build_target_curve_rows};
use super::surrogate_fit::{SurrogateStageOutput, fit_surrogate_stage};
use super::target_opt::{Stage25Context, Stage25Scratch, evaluate_config_target_opt};
use super::types::{
    CfgStat, ConvergencePoint, RulesetTargetOpt, SnapshotCtx, SnapshotPlan,
    format_loop5_model_name, lookup_manifest_model_info, round_n,
};
use anyhow::{Result, anyhow};
use lablife_lab::surrogate::{
    BoardId, MetricId, PRIMARY_PLAYERS, TargetCurveBasis, eval_feature_sparse_avg,
    format_decoupled_label,
};
use lablife_store::mp::SweepSqliteWriter;
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

/// Loads existing `loops.json`, preserving Loops 0..4 verbatim and deduplicating Loop 5
/// `convergenceHistory` by iteration.
pub(super) fn load_existing_loops_history(
    loops_path: &Path,
) -> (Vec<serde_json::Value>, Vec<ConvergencePoint>) {
    let mut raw_other_loops: Vec<serde_json::Value> = Vec::new();
    let mut convergence_history: Vec<ConvergencePoint> = Vec::new();
    if loops_path.exists()
        && let Ok(text) = std::fs::read_to_string(loops_path)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(arr) = val.get("loops").and_then(|v| v.as_array())
    {
        for item in arr {
            if item.get("loop").and_then(serde_json::Value::as_u64) == Some(5) {
                if let Some(ch) = item.get("convergenceHistory")
                    && let Ok(pts) = serde_json::from_value::<Vec<ConvergencePoint>>(ch.clone())
                {
                    let mut by_iter: HashMap<u64, ConvergencePoint> = HashMap::new();
                    for pt in pts {
                        by_iter.insert(pt.iteration, pt);
                    }
                    let mut deduped: Vec<ConvergencePoint> = by_iter.into_values().collect();
                    deduped.sort_by_key(|p| p.iteration);
                    convergence_history = deduped;
                }
            } else {
                raw_other_loops.push(item.clone());
            }
        }
    }
    (raw_other_loops, convergence_history)
}

/// Executes Stages 1–8 of the Bayesian snapshot pipeline on `prep_pool`, publishes the atomic
/// SQLite WAL snapshot + `loops.json` + `sweep-status.json`, and returns the next `SnapshotPlan`.
pub(super) async fn compute_and_publish(
    prep_pool: &rayon::ThreadPool,
    ctx: &SnapshotCtx<'_>,
    carry_over_by_board: &mut HashMap<BoardId, Vec<String>>,
    sqlite_writer: &mut SweepSqliteWriter,
    convergence_history: &mut Vec<ConvergencePoint>,
) -> Result<SnapshotPlan> {
    let t_snap = Instant::now();
    let (
        meta_entries,
        sqlite_config_rows,
        surrogate_rows,
        sqlite_target_curves,
        loops_payload,
        sweep_status,
        prep_ms,
        fit_ms,
        t25_ms,
        t3_ms,
        t4_ms,
        json_ms,
        is_lazy_mode,
        pool_len,
        total_measured_configs,
        historical_measured_configs,
        total_cartesian,
        measured_by_board,
        headline_board,
        best_j_mean,
        best_j_ci90,
        frontier_width_mean,
        pareto_hv,
        best_id,
        plan_out,
    ) = prep_pool.install(|| -> Result<_> {
        let mut pool_stage = build_active_pool(ctx, carry_over_by_board);

        // 2. Full-WAL Two-Regime Hierarchical Pooled Ridge + CRN Control Variates + Margin Co-Kriging
        let SurrogateStageOutput {
            crn_cv,
            hier_results,
            ec_margin_aux,
            ec_margin_rho,
            cp_margin_aux,
            cp_margin_rho,
        } = fit_surrogate_stage(ctx.measured, &pool_stage.fp_owned);
        let fit_ms = t_snap.elapsed().as_secs_f64() * 1000.0;

        // 2.5. Per-Ruleset Decoupled Target Curve Sweep
        let t_stage25 = Instant::now();
        let target_basis =
            TargetCurveBasis::new(&pool_stage.fp_owned, pool_stage.t_min, pool_stage.t_max);
        let n_t_global = target_basis.n_t;
        let target_opts: Vec<RulesetTargetOpt> = {
            let s25_ctx = Stage25Context {
                fp: &pool_stage.fp_owned,
                hier_results: &hier_results,
                crn_cv: &crn_cv,
                ec_margin_aux: &ec_margin_aux,
                ec_margin_rho,
                cp_margin_aux: &cp_margin_aux,
                cp_margin_rho,
                target_basis: &target_basis,
                bgg_grad_by_p: ctx.bgg_grad_by_p,
                measured: ctx.measured,
                measured_targets_by_rule: &pool_stage.measured_targets_by_rule,
                t_min: pool_stage.t_min,
                t_max: pool_stage.t_max,
            };
            pool_stage
                .pool
                .par_iter()
                .map_init(
                    || Stage25Scratch::new(n_t_global),
                    |sc, c| evaluate_config_target_opt(&s25_ctx, sc, c, false).0,
                )
                .collect()
        };
        for (c, opt) in pool_stage.pool.iter_mut().zip(target_opts.iter()) {
            c.targets_by_p = opt.optimal;
            c.label = format_decoupled_label(&c.axes, c.board, &c.targets_by_p);
            c.sparse = eval_feature_sparse_avg(&pool_stage.fp_owned, &c.axes, &c.targets_by_p);
        }
        let t25_ms = t_stage25.elapsed().as_secs_f64() * 1000.0;

        // 3. Parallel 5x5 Co-Kriging Posterior + Correlated Cholesky MC Draws
        let t_stage3 = Instant::now();
        let mut stage3 = run_stage3_mc(
            ctx,
            &pool_stage.fp_owned,
            &pool_stage.pool,
            &hier_results,
            &target_opts,
        );
        let t3_ms = t_stage3.elapsed().as_secs_f64() * 1000.0;

        // 4–5. Exact Audience + CQR v3 + Audience Ridge Surrogates + Correlated Joint5 & CfgStat
        let stage45 = run_stage4_and_stage5(
            ctx,
            &pool_stage.fp_owned,
            &pool_stage.pool,
            &pool_stage.in_active_sweep,
            &pool_stage.measured_targets_by_rule,
            &stage3,
        )?;
        let t4_ms = stage45.t4_ms;
        let mut surrogate_rows = std::mem::take(&mut stage3.surrogate_rows);
        surrogate_rows.extend(stage45.aud_surrogates.iter().cloned());

        // 6–8. Frontier/Equalization Acquisition Weights + Pareto Sweep + Persist Selection
        let s25_ctx = Stage25Context {
            fp: &pool_stage.fp_owned,
            hier_results: &hier_results,
            crn_cv: &crn_cv,
            ec_margin_aux: &ec_margin_aux,
            ec_margin_rho,
            cp_margin_aux: &cp_margin_aux,
            cp_margin_rho,
            target_basis: &target_basis,
            bgg_grad_by_p: ctx.bgg_grad_by_p,
            measured: ctx.measured,
            measured_targets_by_rule: &pool_stage.measured_targets_by_rule,
            t_min: pool_stage.t_min,
            t_max: pool_stage.t_max,
        };
        let mut plan_stage = build_snapshot_plan(
            ctx,
            &pool_stage,
            &s25_ctx,
            n_t_global,
            &target_opts,
            &stage3,
            &stage45,
            carry_over_by_board,
        );
        let prep_ms = t_snap.elapsed().as_secs_f64() * 1000.0;

        let t_json = Instant::now();
        let rows_out = build_config_rows(
            ctx,
            &pool_stage,
            &target_opts,
            &stage3,
            &stage45,
            &plan_stage,
        )?;
        let json_ms = t_json.elapsed().as_secs_f64() * 1000.0;

        let sqlite_target_curves = build_target_curve_rows(
            ctx,
            &pool_stage,
            &s25_ctx,
            n_t_global,
            &target_opts,
            &stage3,
            &stage45,
            &mut plan_stage,
        );

        let pool = &pool_stage.pool;
        let active_boards = &ctx.space.boards;
        let headline_board = plan_stage.headline_board;
        let max_cell_n = ctx.sweep_cfg.sampler.max_cell_n;
        let alpha = ctx.sweep_cfg.sampler.frontier_alpha.clamp(0.0, 1.0);

        let mut ranked_headline: Vec<&CfgStat> = stage45
            .stats_per_cfg
            .iter()
            .filter(|s| pool_stage.in_active_sweep[s.ci] && pool[s.ci].board == headline_board)
            .collect();
        ranked_headline.sort_by(|a, b| {
            usize::from(pool[b.ci].coherent && b.p_gate_pass >= 0.5)
                .cmp(&usize::from(pool[a.ci].coherent && a.p_gate_pass >= 0.5))
                .then_with(|| b.j_mean.total_cmp(&a.j_mean))
        });
        let best = ranked_headline
            .first()
            .copied()
            .ok_or_else(|| anyhow!("no configs on headline board"))?;
        let top8 = &ranked_headline[..ranked_headline.len().min(8)];
        let frontier_width_mean = top8.iter().map(|e| e.j_ci90[1] - e.j_ci90[0]).sum::<f64>()
            / (top8.len().max(1) as f64);
        let now_iso = jiff::Timestamp::now().to_string();

        let bayesian_run = serde_json::json!({
            "status": ctx.status,
            "iteration": ctx.iteration,
            "activeGridSize": pool_stage.total_cartesian,
            "measuredConfigs": rows_out.total_measured_configs,
            "historicalMeasuredConfigs": rows_out.historical_measured_configs,
            "totalGames": ctx.total_games,
            "totalLeaves": ctx.total_leaves,
            "throughputEvalsPerSec": ctx.last_evals_per_sec.round() as u64,
            "paretoHypervolume": round_n(plan_stage.pareto_hv, 100.0),
            "paretoFrontierCount": plan_stage.pareto_set.len(),
            "topJoint5": round_n(best.j_mean, 100.0),
            "topJoint5Ci90": [round_n(best.j_ci90[0], 100.0), round_n(best.j_ci90[1], 100.0)],
            "topConfigKey": pool[best.ci].key,
            "acquisitionMix": { "lucbFrac": round_n(alpha, 100.0), "coverageFrac": round_n(1.0 - alpha, 100.0) },
            "updatedAt": now_iso,
        });

        let canary_report = evaluate_canaries(ctx.measured, ctx.mechanic_totals);
        if !canary_report.healthy {
            let first_msg = canary_report
                .alerts
                .first()
                .map_or("unknown", |a| a.message.as_str());
            eprintln!(
                "[iter {}] WARNING: canary alert (non_finite={} fizzle={} dead={} skew={} stall={}): {first_msg}",
                ctx.iteration,
                canary_report.non_finite_count,
                canary_report.high_fizzle_count,
                canary_report.dead_mechanic_count,
                canary_report.high_seat_skew_count,
                canary_report.high_stall_count,
            );
        }

        let sweep_status = serde_json::json!({
            "status": if ctx.status == "seeding" { "running" } else { ctx.status },
            "configUpdatedAt": ctx.sweep_cfg.updated_at,
            "activeGridSize": pool_stage.total_cartesian,
            "measuredConfigs": rows_out.total_measured_configs,
            "historicalMeasuredConfigs": rows_out.historical_measured_configs,
            "measuredCells": rows_out.total_measured_cells,
            "totalCells": pool_stage.total_cartesian * PRIMARY_PLAYERS.len(),
            "walCellCount": ctx.measured.len(),
            "totalGames": ctx.total_games,
            "iteration": ctx.iteration,
            "evalsPerSec": ctx.last_evals_per_sec.round() as u64,
            "gamesPerSec": round_n(ctx.last_games_per_sec, 100.0),
            "lastBatchSummary": ctx.last_batch_summary,
            "warning": ctx.last_config_warning,
            "canaries": canary_report,
            "updatedAt": now_iso,
        });

        let existing_pos = convergence_history
            .iter()
            .position(|pt| pt.iteration == ctx.iteration);
        let (event_note, extra) = existing_pos.map_or_else(
            || (None, BTreeMap::new()),
            |pos| {
                (
                    convergence_history[pos].event_note.clone(),
                    convergence_history[pos].extra.clone(),
                )
            },
        );
        let conv_pt = ConvergencePoint {
            iteration: ctx.iteration,
            cumulative_games: ctx.total_games,
            measured_configs: rows_out.total_measured_configs,
            pareto_hypervolume: round_n(plan_stage.pareto_hv, 100.0),
            top_eb5: round_n(best.ai_mean, 100.0),
            top_joint5: round_n(best.j_mean, 100.0),
            top_joint5_ci90: [round_n(best.j_ci90[0], 100.0), round_n(best.j_ci90[1], 100.0)],
            frontier_width_mean: round_n(frontier_width_mean, 100.0),
            timestamp: now_iso.clone(),
            event_note,
            extra,
        };
        if let Some(pos) = existing_pos {
            convergence_history[pos] = conv_pt;
        } else {
            convergence_history.push(conv_pt);
        }
        if convergence_history.len() > 360 {
            let drain_n = convergence_history.len() - 360;
            convergence_history.drain(0..drain_n);
        }

        let best_by_board: Vec<String> = active_boards
            .iter()
            .map(|&bd| {
                let top = stage45
                    .stats_per_cfg
                    .iter()
                    .filter(|s| {
                        pool_stage.in_active_sweep[s.ci]
                            && pool[s.ci].board == bd
                            && pool[s.ci].coherent
                            && s.p_gate_pass >= 0.5
                    })
                    .max_by(|a, b| a.j_mean.total_cmp(&b.j_mean));
                if let Some(t) = top {
                    format!(
                        "{} #1: {} — Joint5 {:.2} [{:.2}, {:.2}] (measured {}/{})",
                        bd.label(),
                        pool[t.ci].label,
                        t.j_mean,
                        t.j_ci90[0],
                        t.j_ci90[1],
                        rows_out.measured_by_board[&bd],
                        ctx.space.per_board_total
                    )
                } else {
                    format!(
                        "{}: {}/{} measured",
                        bd.label(),
                        rows_out.measured_by_board[&bd],
                        ctx.space.per_board_total
                    )
                }
            })
            .collect();

        let board_names = active_boards
            .iter()
            .map(|b| b.label())
            .collect::<Vec<_>>()
            .join(" + ");
        let model_display = format_loop5_model_name(&ctx.cfg.model_label);
        let loop5_entry = serde_json::json!({
            "loop": 5,
            "name": format!("Loop 5 — {model_display} + Rust Uncapped SQLite Bayesian Explorer ({board_names})"),
            "model": ctx.cfg.model_label,
            "completedAt": now_iso,
            "totalConfigs": pool_stage.total_cartesian,
            "cumulativeGames": ctx.total_games,
            "datasetFile": "mp-sweep.sqlite",
            "audienceModelCommit": "rust-audience-parity-v1",
            "epoch": "mp-bayesian",
            "mode": "bayesian-streaming",
            "paretoHypervolume": round_n(plan_stage.pareto_hv, 100.0),
            "topEb5": round_n(best.ai_mean, 100.0),
            "topJoint5": round_n(best.j_mean, 100.0),
            "topJoint5Ci90": [round_n(best.j_ci90[0], 100.0), round_n(best.j_ci90[1], 100.0)],
            "bestConfigKey": pool[best.ci].key,
            "configsEvaluated": rows_out.total_measured_configs,
            "activeGridSize": pool_stage.total_cartesian,
            "promotedCount": plan_stage.pareto_set.len(),
            "prunedCount": rows_out.settled_count,
            "acquisitionStrategy": format!("{}-rust-sqlite-cap{}-a{}", if pool_stage.is_lazy_mode { "lazy" } else { "exact" }, max_cell_n, (alpha * 100.0).round() as i64),
            "convergenceHistory": convergence_history,
            "summary": format!("Pure-Rust streaming Bayesian exploration across {} Sweep Designer configs (2P–5P, cap N<={max_cell_n}). Iter {}: {}/{} measured ({} games), {} Top Joint {:.2} [{:.2}, {:.2}].", pool_stage.total_cartesian, ctx.iteration, rows_out.total_measured_configs, pool_stage.total_cartesian, ctx.total_games, headline_board.label(), best.j_mean, best.j_ci90[0], best.j_ci90[1]),
            "keyDiscoveries": best_by_board,
            "nextOpportunities": [
                if ctx.status == "complete" {
                    format!("All {} selected permutations converged to cap N={max_cell_n}.", pool_stage.total_cartesian)
                } else {
                    format!("Weighted-random sampling ({:.0}% frontier / {:.0}% tempered equalization) streaming into mp-sweep.sqlite.", alpha * 100.0, (1.0 - alpha) * 100.0)
                }
            ],
        });

        let mut all_loops = ctx.raw_other_loops.to_vec();
        all_loops.push(loop5_entry);
        let loops_payload = serde_json::json!({
            "schemaVersion": 2,
            "updatedAt": now_iso,
            "loops": all_loops,
        });

        let canonical_meta_cfg = ctx.space.canonical_sweep_config_for_meta();
        let manifest_info = lookup_manifest_model_info(&ctx.cfg.checkpoint);
        let mut meta_entries: Vec<(&str, String)> = vec![
            (
                "schemaVersion",
                lablife_store::mp::MP_SWEEP_SCHEMA_VERSION.to_string(),
            ),
            (
                "projectionVersion",
                lablife_audience::PROJECTION_VERSION.to_owned(),
            ),
            ("epoch", "mp-bayesian".to_owned()),
            ("model", ctx.cfg.model_label.clone()),
            ("encoder_hash", lablife_ai::encoder::MP_ENCODER_HASH.to_string()),
            ("generatedAt", now_iso),
            ("configUpdatedAt", ctx.sweep_cfg.updated_at.clone()),
            ("headlineBoard", headline_board.as_str().to_owned()),
            ("totalCartesianConfigs", pool_stage.total_cartesian.to_string()),
            (
                "standardPlayCoherentPassing",
                plan_stage.headline_passing_len.to_string(),
            ),
            ("bayesianRunJson", bayesian_run.to_string()),
            ("sweepStatusJson", sweep_status.to_string()),
            (
                "activeSweepConfigJson",
                serde_json::to_string(&canonical_meta_cfg)?,
            ),
            ("featurePlanJson", serde_json::to_string(&pool_stage.fp_owned)?),
            ("bggGradByPJson", serde_json::to_string(ctx.bgg_grad_by_p)?),
            ("cohortIdsJson", serde_json::to_string(ctx.cohort_ids)?),
        ];
        if let Some((mid, msha)) = manifest_info {
            meta_entries.push(("model_id", mid));
            meta_entries.push(("model_sha256", msha));
        }
        if let Some(model) = ctx.cqr_model {
            meta_entries.push(("cqrModelFingerprint", model.fingerprint()));
            meta_entries.push(("cqrFeatureSpecHash", model.feature_spec_hash.clone()));
        }

        let turns_fits = &hier_results[MetricId::Turns.index()].per_p_fits;
        let turns_beta_by_p: [Vec<f64>; 5] = std::array::from_fn(|pi| turns_fits[pi].beta.clone());
        let turns_n_obs = turns_fits[..PRIMARY_PLAYERS.len()]
            .iter()
            .map(|f| f.n_obs)
            .min()
            .unwrap_or(0);
        let best_j_mean = best.j_mean;
        let best_j_ci90 = best.j_ci90;
        let best_id = pool[best.ci].id.clone();
        let pool_len = pool.len();

        let plan_out = SnapshotPlan {
            is_lazy_mode: pool_stage.is_lazy_mode,
            feature_plan: pool_stage.fp_owned,
            frontier_by_board: plan_stage.frontier_by_board,
            measured_equal_by_board: plan_stage.measured_equal_by_board,
            all_exact_by_board: plan_stage.all_exact_by_board,
            unmeas_board_count: plan_stage.unmeas_board_count,
            u_eff_by_board: plan_stage.u_eff_by_board,
            avg_unmeas_equal_w: plan_stage.avg_unmeas_equal_w,
            measured_keys_by_board: pool_stage.measured_keys_by_board,
            d_opt_cov: stage3.d_opt_cov,
            d_opt_dim: stage3.d_opt_dim,
            turns_beta_by_p,
            turns_n_obs,
            has_any_eligible: plan_stage.has_any_eligible,
        };
        Ok((
            meta_entries,
            rows_out.sqlite_config_rows,
            surrogate_rows,
            sqlite_target_curves,
            loops_payload,
            sweep_status,
            prep_ms,
            fit_ms,
            t25_ms,
            t3_ms,
            t4_ms,
            json_ms,
            pool_stage.is_lazy_mode,
            pool_len,
            rows_out.total_measured_configs,
            rows_out.historical_measured_configs,
            pool_stage.total_cartesian,
            rows_out.measured_by_board,
            headline_board,
            best_j_mean,
            best_j_ci90,
            frontier_width_mean,
            plan_stage.pareto_hv,
            best_id,
            plan_out,
        ))
    })?;

    let t_sql = Instant::now();
    let pub_summary = sqlite_writer
        .publish_snapshot(
            &meta_entries,
            &sqlite_config_rows,
            &surrogate_rows,
            &sqlite_target_curves,
            true,
        )
        .await?;
    let seq = pub_summary.seq;

    if !ctx.cfg.dry_run {
        lablife_store::io::atomic_write_json(&ctx.cfg.loops_path, &loops_payload, false)?;
        lablife_store::io::atomic_write_json(&ctx.cfg.sweep_status_path, &sweep_status, false)?;
    }

    let sql_ms = t_sql.elapsed().as_secs_f64() * 1000.0;
    let ms = t_snap.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "[iter {}] RUST sqlite publish #{seq} ({}, {}, pool={pool_len}, rows={}, dirty={}/{}, models={}) in {ms:.0}ms (prep={prep_ms:.0}ms[fit={fit_ms:.0} t25={t25_ms:.0} t3={t3_ms:.0} aud={t4_ms:.0}] json={json_ms:.0}ms sql={sql_ms:.0}ms) | meas={total_measured_configs}/{total_cartesian} (hist={historical_measured_configs}, O:{} PM18:{}) | games={} | {} Top5={best_j_mean:.2} [{:.2},{:.2}] | CI90w={frontier_width_mean:.2} | HV={pareto_hv:.1} | Best={best_id}",
        ctx.iteration,
        ctx.status,
        if is_lazy_mode { "LAZY" } else { "EXACT" },
        sqlite_config_rows.len(),
        pub_summary.dirty_configs,
        sqlite_config_rows.len(),
        surrogate_rows.len(),
        measured_by_board[&BoardId::Open],
        measured_by_board[&BoardId::Pm18],
        ctx.total_games,
        headline_board.label(),
        best_j_ci90[0],
        best_j_ci90[1],
    );

    Ok(plan_out)
}
