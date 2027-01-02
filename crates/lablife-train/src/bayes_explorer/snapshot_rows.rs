use super::snapshot_bgg::AudienceStageOutput;
use super::snapshot_mc::Stage3Output;
use super::snapshot_plan::{PlanStageOutput, materialize_and_reconcile_curves};
use super::snapshot_pool::ActivePoolStage;
use super::target_opt::Stage25Context;
use super::types::{
    RulesetTargetOpt, SnapshotCtx, cap_for_players, cell_has_skill_data, is_pruned_scout_cell,
    is_pruned_scout_rule, round_n,
};
use anyhow::Result;
use lablife_audience::CqrUncertaintyOptions;
use lablife_lab::surrogate::{BoardId, MetricId, PRIMARY_PLAYERS};
use lablife_store::mp::{SqliteConfigRow, SqliteTargetCurveRow};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

pub(super) struct ConfigRowsOutput {
    pub(super) sqlite_config_rows: Vec<SqliteConfigRow>,
    pub(super) measured_by_board: HashMap<BoardId, usize>,
    pub(super) total_measured_configs: usize,
    pub(super) all_measured_configs: usize,
    pub(super) total_measured_cells: usize,
    pub(super) settled_count: usize,
}

/// Serializes persisted config rows (`configs` SQLite table) in parallel and aggregates
/// board-level measurement counts.
pub(super) fn build_config_rows(
    ctx: &SnapshotCtx<'_>,
    pool_stage: &ActivePoolStage,
    target_opts: &[RulesetTargetOpt],
    stage3: &Stage3Output,
    stage45: &AudienceStageOutput,
    plan_stage: &PlanStageOutput,
) -> Result<ConfigRowsOutput> {
    let pool = &pool_stage.pool;
    let max_cell_n = ctx.sweep_cfg.sampler.max_cell_n;
    let t_min = pool_stage.t_min;
    let t_max = pool_stage.t_max;
    let post_and_slices = &stage3.post_and_slices;
    let stats_per_cfg = &stage45.stats_per_cfg;

    let built_rows = plan_stage
        .to_persist
        .par_iter()
        .map(|&stat_idx| -> Result<_> {
            let s = &stats_per_cfg[stat_idx];
            let c = &pool[s.ci];
            let cells = &post_and_slices[s.ci].0;
            let aud = &stage45.aud_by_key[&c.key];
            let is_meas = s.rule_has_wal_games;
            let in_active = pool_stage.in_active_sweep[s.ci];
            let all_settled = !in_active
                || is_pruned_scout_rule(cells, s.p_gate_pass)
                || PRIMARY_PLAYERS.iter().enumerate().all(|(pi, &p)| {
                    let pc = &cells[pi];
                    pc.ec_n >= cap_for_players(max_cell_n, p) || is_pruned_scout_cell(pc)
                });
            let bucket = if !in_active || all_settled {
                "settled"
            } else if plan_stage.cfg_front_score[s.ci] >= plan_stage.cfg_equal_score[s.ci]
                && s.p_gate_pass >= 0.4
            {
                "lucb"
            } else {
                "coverage"
            };

            let n_p = PRIMARY_PLAYERS.len() as f64;
            let mut cells_json_vec = Vec::with_capacity(PRIMARY_PLAYERS.len());
            let (mut raw_sum, mut raw246_sum, mut sk_sum, mut pc_sum) = (0.0, 0.0, 0.0, 0.0);
            let (mut ar_sum, mut fr_sum, mut tr_sum, mut p95_max) = (0.0, 0.0, 0.0, 0.0f64);
            let (mut sd_sum, mut ls_sum, mut ded_sum, mut vl_sum, mut sr_sum) =
                (0.0, 0.0, 0.0, 0.0, 0.0);
            let mut ok_all = true;
            let mut n_sum = 0usize;
            let mut local_meas_cells = 0usize;

            for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
                let pc = &cells[pi];
                let hit = ctx.lookup_measured(c, p);
                if hit.is_some_and(|h| h.row.games_per_match > 0) {
                    local_meas_cells += 1;
                }
                let has_skill = hit.is_some_and(cell_has_skill_data);
                let raw_pm_v = if has_skill {
                    hit.map_or(pc.pm_mean, |h| f64::from(h.row.pareto_mean))
                } else {
                    pc.pm_mean
                };
                // Export consistent shrunk 5x5 Co-Kriged posterior in `detail_json.cells` so
                // `PlayerCountStrip` agrees with `TargetCurvesPanel` and `pm` always sits inside `ci90`!
                let pm_v = pc.pm_mean;
                let sk_v = pc.point_ai.sk;
                let pc_v = pc.point_ai.pc;
                let ar_v = pc.point_ai.ar;
                let fr_v = pc.point_ai.fr;
                let tr_v = pc.post_mean[4];
                let p95_v = pc.post_mean[5];
                let sd_v = pc.post_mean[7];
                let ls_v = pc.post_mean[12];
                let vl_v = pc.post_mean[18];
                let de_v = pc.post_mean[19];
                let ok_v = pc.p_ok >= 0.5;

                raw_sum += raw_pm_v;
                if matches!(p, 2 | 4 | 6) {
                    raw246_sum += raw_pm_v;
                }
                sk_sum += sk_v;
                pc_sum += pc_v;
                ar_sum += ar_v;
                fr_sum += fr_v;
                tr_sum += tr_v;
                p95_max = p95_max.max(p95_v);
                sd_sum += sd_v;
                ls_sum += ls_v;
                ded_sum += de_v;
                vl_sum += vl_v;
                sr_sum += pc.post_mean[MetricId::ScoringRate.index()];
                if !ok_v {
                    ok_all = false;
                }
                n_sum += pc.n;

                cells_json_vec.push(serde_json::json!({
                    "p": p,
                    "t": c.targets_by_p[p],
                    "n": pc.n,
                    "pm": round_n(pm_v, 100.0),
                    "sk": round_n(sk_v, 10.0),
                    "pc": round_n(pc_v, 10.0),
                    "ar": round_n(ar_v, 10.0),
                    "fr": round_n(fr_v, 10.0),
                    "tr": round_n(tr_v, 10.0),
                    "p95": p95_v.round() as i64,
                    "sd": round_n(sd_v * 100.0, 10.0),
                    "ls": round_n(ls_v * 100.0, 10.0),
                    "vl": round_n(vl_v, 100.0),
                    "de": round_n(de_v, 100.0),
                    "ok": ok_v,
                    "se": round_n(pc.se_pm, 100.0),
                    "ci90": [round_n(pc.ci90_pm[0], 100.0), round_n(pc.ci90_pm[1], 100.0)],
                    "pOk": round_n(pc.p_ok, 1000.0),
                }));
            }

            let ai246 = f64::midpoint(cells[0].pm_mean, cells[2].pm_mean);
            let avg_n = ((n_sum as f64) / n_p).round() as i32;
            let primary_bgg = stage45.primary_bgg_by_ci[s.ci];
            let cqr_opt = stage45.cqr_by_ci[s.ci].map(|cq| {
                cq.with_uncertainty(CqrUncertaintyOptions {
                    is_surrogate: !s.rule_has_wal_games || avg_n == 0,
                    avg_n: Some(f64::from(avg_n)),
                    surrogate_bgg_ci90: Some(s.bgg_ci90),
                    include_bridge_epistemic_sd: true,
                })
            });
            let bgg_norm = cqr_opt.map_or_else(
                || ((primary_bgg - 3.0) * 20.0).clamp(0.0, 100.0),
                |cq| cq.bgg_norm_100,
            );
            let joint246 = 0.55 * ai246 + 0.45 * bgg_norm;
            let loss_pct = round_n((ls_sum / n_p) * 100.0, 10.0);
            let ded = round_n(ded_sum / n_p, 100.0);
            let teach_min = round_n(aud.teach_min, 100.0);

            let ai_json = serde_json::json!({
                "raw": round_n(raw_sum / n_p, 100.0),
                "raw246": round_n(raw246_sum / 2.0, 100.0),
                "eb246": round_n(ai246, 100.0),
                "eb5": round_n(s.ai_mean, 100.0),
                "se": round_n(s.ai_se, 100.0),
                "stratumMu0": round_n(s.prior_ai_mean, 100.0),
                "ci90Lo": round_n(s.ai_ci90[0], 100.0),
                "ci90Hi": round_n(s.ai_ci90[1], 100.0),
                "ci95Lo": round_n(s.ai_ci95[0], 100.0),
                "ci95Hi": round_n(s.ai_ci95[1], 100.0),
                "pGatePass": round_n(s.p_gate_pass, 1000.0),
                "avgN": avg_n,
                "skill": round_n(sk_sum / n_p, 10.0),
                "pacing": round_n(pc_sum / n_p, 10.0),
                "arc": round_n(ar_sum / n_p, 10.0),
                "fairness": round_n(fr_sum / n_p, 10.0),
                "turns": round_n(tr_sum / n_p, 10.0),
                "p95": p95_max.round() as i64,
                "sdPct": round_n((sd_sum / n_p) * 100.0, 10.0),
                "lossPct": loss_pct,
                "ded": ded,
                "vl": round_n(vl_sum / n_p, 100.0),
                "scoringRate": round_n(sr_sum / n_p, 1000.0),
            });

            let mut audience_summary_json = serde_json::json!({
                "coalition": round_n(aud.coalition, 10000.0),
                "bggNorm100": round_n(bgg_norm, 100.0),
                "coreBgg": round_n(aud.core_bgg, 1000.0),
                "addrBgg": round_n(aud.addr_bgg, 1000.0),
                "buyerBgg": round_n(aud.buyer_bgg, 1000.0),
                "churnPct": round_n(aud.churn_pct, 100.0),
                "strategy24p": round_n(aud.strategy_24p, 1000.0),
                "social46p": round_n(aud.social_46p, 1000.0),
                "lossAversion": round_n(aud.loss_aversion, 1000.0),
                "teachMin": teach_min,
                "weight": round_n(aud.weight, 100.0),
                "playTimeMin": aud.play_time_min,
                "sweetMaxP": aud.sweet_max_p,
                "bestAt": aud.best_at,
                "paretoAudience": aud.pareto_audience,
            });
            if let Some(cq) = cqr_opt
                && let Some(obj) = audience_summary_json.as_object_mut()
            {
                obj.insert("cqrBgg".to_owned(), serde_json::json!(cq.cqr_bgg));
                obj.insert(
                    "cqrCatalogBgg".to_owned(),
                    serde_json::json!(cq.cqr_catalog_bgg),
                );
                obj.insert(
                    "cqrExecDelta".to_owned(),
                    serde_json::json!(cq.cqr_exec_delta),
                );
                obj.insert("cqr80".to_owned(), serde_json::json!(cq.cqr80));
                obj.insert("cqr90".to_owned(), serde_json::json!(cq.cqr90));
                obj.insert("probBgg750".to_owned(), serde_json::json!(cq.prob_bgg750));
                obj.insert("probBgg785".to_owned(), serde_json::json!(cq.prob_bgg785));
            }

            let cohorts_json: Vec<serde_json::Value> = aud
                .cohorts
                .iter()
                .map(|(cid, bgg, ch)| {
                    serde_json::json!({
                        "id": cid,
                        "bgg": round_n(*bgg, 100.0),
                        "churn": round_n(*ch * 100.0, 10.0),
                    })
                })
                .collect();

            let topt = &target_opts[s.ci];
            let target_opt_json = serde_json::json!({
                "optimal": [topt.optimal[2], topt.optimal[3], topt.optimal[4], topt.optimal[5], topt.optimal[6]],
                "monotonic": [topt.monotonic[2], topt.monotonic[3], topt.monotonic[4], topt.monotonic[5], topt.monotonic[6]],
                "atBounds": topt.at_bounds,
                "range": [t_min, t_max],
            });
            let detail_json = serde_json::json!({
                "cells": cells_json_vec,
                "frictions": aud.frictions,
                "cohorts": cohorts_json,
                "poll": aud.poll,
                "targetOpt": target_opt_json,
            });

            let bayes_json = serde_json::json!({
                "source": if is_meas { "measured" } else { "surrogate" },
                "inActiveSweep": in_active,
                "joint5Mean": round_n(s.j_mean, 100.0),
                "joint5Sd": round_n(s.j_sd, 100.0),
                "joint5Ci90": [round_n(s.j_ci90[0], 100.0), round_n(s.j_ci90[1], 100.0)],
                "joint5Ci95": [round_n(s.j_ci95[0], 100.0), round_n(s.j_ci95[1], 100.0)],
                "bggCi90": [round_n(s.bgg_ci90[0], 1000.0), round_n(s.bgg_ci90[1], 1000.0)],
                "pGatePass": round_n(s.p_gate_pass, 1000.0),
                "pPareto": round_n(s.p_pareto, 1000.0),
                "pTopK": round_n(s.p_top_k, 1000.0),
                "acquisitionScore": round_n(plan_stage.cfg_acq_score[s.ci], 100.0),
                "acquisitionBucket": bucket,
                "nextTargetP": s.next_target_p,
                "minCellN": s.min_cell_n,
                "maxCellN": s.max_cell_n,
                "totalGames": s.rule_total_games.max(s.total_cell_games),
                "targetOpt": target_opt_json,
            });

            let tags: Vec<&str> = if is_meas {
                if c.board == BoardId::Open {
                    vec!["mp"]
                } else {
                    vec!["mp", c.board.as_str()]
                }
            } else {
                vec!["mp-surrogate"]
            };

            let row = SqliteConfigRow {
                key: c.key.clone(),
                id: c.id.clone(),
                label: c.label.clone(),
                board: c.board.as_str().to_owned(),
                hazard_move: c.axes.hazard_move.clone(),
                fresh_hex: c.axes.fresh_hex.clone(),
                goal_swap: c.axes.goal_swap.clone(),
                sanctuary_slot: c.axes.sanctuary_slot.clone(),
                sanctuary_mode: c.axes.sanctuary_mode.clone(),
                luck: c.axes.luck.clone(),
                philosophy_mode: c.axes.philosophy_mode.clone(),
                command: c.axes.command.clone(),
                stealth_mode: c.axes.stealth_mode.clone(),
                charm_mode: c.axes.charm_mode.clone(),
                chapters_mode: c.axes.chapters_mode.clone(),
                side_hustle_mode: c.axes.side_hustle_mode.clone(),
                greed_reinvention: c.axes.greed_reinvention.clone(),
                target_seg: c.target_seg.clone(),
                source: if is_meas { "measured" } else { "surrogate" },
                coherent: i32::from(c.coherent),
                ok_all: i32::from(ok_all),
                joint_pareto_std: i32::from(plan_stage.pareto_set.contains(&s.ci)),
                avg_n,
                eb246: round_n(ai246, 100.0),
                eb5: round_n(s.ai_mean, 100.0),
                raw_ai: round_n(raw_sum / n_p, 100.0),
                coalition: round_n(aud.coalition, 10000.0),
                joint_score: round_n(joint246, 100.0),
                joint_score_5p: round_n(s.j_mean, 100.0),
                loss_pct,
                ded,
                teach_min,
                acq_score: round_n(plan_stage.cfg_acq_score[s.ci], 100.0),
                tags_json: serde_json::to_string(&tags)?,
                axes_json: serde_json::to_string(&c.axes)?,
                ai_json: ai_json.to_string(),
                audience_summary_json: audience_summary_json.to_string(),
                bayes_json: bayes_json.to_string(),
                detail_json: detail_json.to_string(),
            };
            Ok((
                row,
                is_meas,
                in_active,
                c.board,
                local_meas_cells,
                all_settled,
            ))
        })
        .collect::<Result<Vec<_>>>()?;

    let mut measured_by_board: HashMap<BoardId, usize> =
        BoardId::ALL.into_iter().map(|b| (b, 0)).collect();
    let mut total_measured_configs = 0usize;
    let mut all_measured_configs = 0usize;
    let mut total_measured_cells = 0usize;
    let mut settled_count = 0usize;
    let mut sqlite_config_rows: Vec<SqliteConfigRow> = Vec::with_capacity(built_rows.len());
    for (row, is_meas, in_active, bd, mc, is_set) in built_rows {
        if is_meas {
            all_measured_configs += 1;
            if in_active {
                *measured_by_board.entry(bd).or_insert(0) += 1;
                total_measured_configs += 1;
            }
        }
        if in_active {
            total_measured_cells += mc;
            if is_set {
                settled_count += 1;
            }
        }
        sqlite_config_rows.push(row);
    }

    Ok(ConfigRowsOutput {
        sqlite_config_rows,
        measured_by_board,
        total_measured_configs,
        all_measured_configs,
        total_measured_cells,
        settled_count,
    })
}

/// Builds `target_curves` SQLite rows for Top-250 configs per active board + Top-400 multi-target configs.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_target_curve_rows(
    ctx: &SnapshotCtx<'_>,
    pool_stage: &ActivePoolStage,
    s25_ctx: &Stage25Context<'_>,
    n_t_global: usize,
    target_opts: &[RulesetTargetOpt],
    stage3: &Stage3Output,
    stage45: &AudienceStageOutput,
    plan_stage: &mut PlanStageOutput,
) -> Vec<SqliteTargetCurveRow> {
    let pool = &pool_stage.pool;
    let stats_per_cfg = &stage45.stats_per_cfg;
    let active_boards = &ctx.space.boards;
    let t_min = pool_stage.t_min;
    let t_max = pool_stage.t_max;

    let mut curve_persist_set: HashSet<usize> = HashSet::new();
    for &bd in active_boards {
        let mut bd_stats: Vec<usize> = plan_stage
            .to_persist
            .iter()
            .copied()
            .filter(|&idx| {
                let ci = stats_per_cfg[idx].ci;
                pool_stage.in_active_sweep[ci] && pool[ci].board == bd
            })
            .collect();
        bd_stats.sort_by(|&a, &b| stats_per_cfg[b].j_mean.total_cmp(&stats_per_cfg[a].j_mean));
        for idx in bd_stats.into_iter().take(250) {
            curve_persist_set.insert(stats_per_cfg[idx].ci);
        }
    }
    // Keep curves warm for top historically measured leaders even when outside the active mask.
    for bd in BoardId::ALL {
        let mut hist_stats: Vec<usize> = plan_stage
            .to_persist
            .iter()
            .copied()
            .filter(|&idx| {
                let s = &stats_per_cfg[idx];
                !pool_stage.in_active_sweep[s.ci]
                    && s.rule_has_wal_games
                    && pool[s.ci].board == bd
                    && !curve_persist_set.contains(&s.ci)
            })
            .collect();
        hist_stats.sort_by(|&a, &b| stats_per_cfg[b].j_mean.total_cmp(&stats_per_cfg[a].j_mean));
        for idx in hist_stats.into_iter().take(100) {
            curve_persist_set.insert(stats_per_cfg[idx].ci);
        }
    }
    let mut multi_target_stats: Vec<usize> = plan_stage
        .to_persist
        .iter()
        .copied()
        .filter(|&idx| {
            let ci = stats_per_cfg[idx].ci;
            target_opts[ci].distinct_targets_measured >= 2 && !curve_persist_set.contains(&ci)
        })
        .collect();
    multi_target_stats.sort_by(|&a, &b| {
        let sa = &stats_per_cfg[a];
        let sb = &stats_per_cfg[b];
        usize::from(pool_stage.in_active_sweep[sb.ci])
            .cmp(&usize::from(pool_stage.in_active_sweep[sa.ci]))
            .then_with(|| sb.j_mean.total_cmp(&sa.j_mean))
    });
    for idx in multi_target_stats.into_iter().take(400) {
        curve_persist_set.insert(stats_per_cfg[idx].ci);
    }

    let mut curve_cis: Vec<usize> = curve_persist_set.into_iter().collect();
    curve_cis.sort_unstable();
    let missing_curve_cis: Vec<usize> = curve_cis
        .iter()
        .copied()
        .filter(|ci| !plan_stage.materialized_curves.contains_key(ci))
        .collect();
    if !missing_curve_cis.is_empty() {
        plan_stage
            .materialized_curves
            .extend(materialize_and_reconcile_curves(
                &missing_curve_cis,
                pool,
                s25_ctx,
                n_t_global,
                target_opts,
                &stage3.post_and_slices,
                &stage45.primary_bgg_by_ci,
            ));
    }

    let mut sqlite_target_curves: Vec<SqliteTargetCurveRow> = Vec::with_capacity(
        curve_cis.len() * PRIMARY_PLAYERS.len() * ((t_max - t_min + 1) as usize),
    );
    for ci in curve_cis {
        let c = &pool[ci];
        let topt = &target_opts[ci];
        let Some(curves) = plan_stage.materialized_curves.get(&ci) else {
            continue;
        };
        for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
            let opt_t = topt.optimal[p];
            for pt in &curves[pi] {
                sqlite_target_curves.push(SqliteTargetCurveRow {
                    config_key: c.key.clone(),
                    players: p as i32,
                    target: i32::from(pt.target),
                    n: pt.n as i32,
                    is_opt: i32::from(pt.target == opt_t),
                    pm: round_n(pt.pm, 100.0),
                    se: round_n(pt.se, 100.0),
                    ci90_lo: round_n(pt.ci90[0], 100.0),
                    ci90_hi: round_n(pt.ci90[1], 100.0),
                    turns: round_n(pt.turns, 100.0),
                    p95: round_n(pt.p95, 100.0),
                    sd_pct: round_n(pt.sd_pct, 100.0),
                    skill: round_n(pt.skill, 100.0),
                    pacing: round_n(pt.pacing, 100.0),
                    arc: round_n(pt.arc, 100.0),
                    fairness: round_n(pt.fairness, 100.0),
                    loss_pct: round_n(pt.loss_pct, 100.0),
                    p_ok: round_n(pt.p_ok, 1000.0),
                    bgg_delta: round_n(pt.bgg_delta, 10000.0),
                    joint_p: round_n(pt.joint_p, 100.0),
                });
            }
        }
    }
    sqlite_target_curves
}
