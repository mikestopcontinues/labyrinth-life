use super::snapshot_mc::Stage3Output;
use super::types::{COST_FACTOR, CfgStat, JointDrawTuple, SnapshotCtx, cap_for_players, round_n};
use anyhow::{Context, Result};
use lablife_audience::{
    AudienceInput, CqrAudienceSummaryInput, CqrEvaluationOutput, CqrTelemetryInput,
    CqrUncertaintyOptions, RankedAudienceResult, evaluate_cqr_ruleset,
    rank_permutations_on_audience_pareto_frontier,
};
use lablife_lab::surrogate::{
    BoardId, FeaturePlanSpec, GridConfig, MetricId, PRIMARY_PLAYERS, SparseRow, TOP_K_KITS,
    fit_weighted_ridge_sparse, pack_beta_f32, pack_csr_matrix, quantile, rule_only_key,
};
use lablife_store::mp::SqliteSurrogateRow;
use rayon::prelude::*;
use std::collections::HashMap;
use std::time::Instant;

pub(super) struct AudienceStageOutput {
    pub(super) aud_by_key: HashMap<String, RankedAudienceResult>,
    pub(super) cqr_by_ci: Vec<Option<CqrEvaluationOutput>>,
    pub(super) primary_bgg_by_ci: Vec<f64>,
    pub(super) aud_surrogates: Vec<SqliteSurrogateRow>,
    pub(super) stats_per_cfg: Vec<CfgStat>,
    pub(super) t4_ms: f64,
}

/// Stage 4 & Stage 5:
/// - Stage 4: Parallel exact Audience evaluation per active board, BGG CQR v3 evaluations,
///   and `players=0` Audience Ridge surrogates across the Active Evaluation Pool.
/// - Stage 5: Correlated Joint5 draws, per-board `P(Pareto)` / `P(Top-K)`, and `CfgStat` rollups.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_stage4_and_stage5(
    ctx: &SnapshotCtx<'_>,
    fp: &FeaturePlanSpec,
    pool: &[GridConfig],
    in_active_sweep: &[bool],
    measured_targets_by_rule: &HashMap<String, Vec<(usize, i16)>>,
    stage3: &Stage3Output,
) -> Result<AudienceStageOutput> {
    let t_stage4 = Instant::now();
    let active_boards = &ctx.space.boards;
    let max_cell_n = ctx.sweep_cfg.sampler.max_cell_n;
    let s_draws = stage3.s_draws;
    let post_and_slices = &stage3.post_and_slices;

    // 4. Parallel exact Audience evaluation per board (active and inactive historical cohorts
    // ranked separately so active `pareto_audience` flags stay pure while every historical row
    // — including unchecked boards — receives exact audience metrics).
    let mut aud_by_key: HashMap<String, RankedAudienceResult> = HashMap::with_capacity(pool.len());
    let mut eval_audience_group = |indices: &[usize]| {
        if indices.is_empty() {
            return;
        }
        let inputs: Vec<AudienceInput<'_>> = indices
            .iter()
            .map(|&i| AudienceInput {
                permutation_id: &pool[i].key,
                label: &pool[i].label,
                ruleset: &pool[i].ruleset,
                slices: &post_and_slices[i].1,
            })
            .collect();
        for r in rank_permutations_on_audience_pareto_frontier(&inputs, ctx.cohort_deck) {
            aud_by_key.insert(r.permutation_id.clone(), r);
        }
    };
    for bd in BoardId::ALL {
        let active_indices: Vec<usize> = pool
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (c.board == bd && in_active_sweep[i]).then_some(i))
            .collect();
        eval_audience_group(&active_indices);
        let inactive_indices: Vec<usize> = pool
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (c.board == bd && !in_active_sweep[i]).then_some(i))
            .collect();
        eval_audience_group(&inactive_indices);
    }

    // Compute exact unified BGG CQR v3 evaluations in parallel across the entire Active Pool!
    let cqr_by_ci: Vec<Option<CqrEvaluationOutput>> = if let Some(model) = ctx.cqr_model {
        pool.par_iter()
            .enumerate()
            .map(|(ci, c)| {
                let cells = &post_and_slices[ci].0;
                let aud = &aud_by_key[&c.key];
                let n_p = PRIMARY_PLAYERS.len() as f64;
                let (mut sk_s, mut pc_s, mut ar_s, mut fr_s) = (0.0, 0.0, 0.0, 0.0);
                let (mut tr_s, mut p95_m, mut sd_s, mut ls_s) = (0.0, 0.0f64, 0.0, 0.0);
                let (mut de_s, mut vl_s, mut sr_s, mut n_sum) = (0.0, 0.0, 0.0, 0usize);
                for pc in &cells[..PRIMARY_PLAYERS.len()] {
                    sk_s += pc.point_ai.sk;
                    pc_s += pc.point_ai.pc;
                    ar_s += pc.point_ai.ar;
                    fr_s += pc.point_ai.fr;
                    tr_s += pc.post_mean[MetricId::Turns.index()];
                    p95_m = p95_m.max(pc.post_mean[MetricId::P95.index()]);
                    sd_s += pc.post_mean[MetricId::SdPlusDraw.index()];
                    ls_s += pc.post_mean[MetricId::UnclampLoss.index()];
                    de_s += pc.post_mean[MetricId::Ded.index()];
                    vl_s += pc.post_mean[MetricId::VoidLive.index()];
                    sr_s += pc.post_mean[MetricId::ScoringRate.index()];
                    n_sum += pc.n;
                }
                let avg_n = ((n_sum as f64) / n_p).round();
                let ai_in = CqrTelemetryInput {
                    skill: round_n(sk_s / n_p, 10.0),
                    pacing: round_n(pc_s / n_p, 10.0),
                    arc: round_n(ar_s / n_p, 10.0),
                    fairness: round_n(fr_s / n_p, 10.0),
                    turns: round_n(tr_s / n_p, 10.0),
                    p95: p95_m.round(),
                    sd_pct: round_n((sd_s / n_p) * 100.0, 10.0),
                    loss_pct: round_n((ls_s / n_p) * 100.0, 10.0),
                    ded: round_n(de_s / n_p, 100.0),
                    vl: round_n(vl_s / n_p, 100.0),
                    avg_n,
                    scoring_rate: Some(round_n(sr_s / n_p, 1000.0)),
                };
                let aud_in = CqrAudienceSummaryInput {
                    loss_aversion: round_n(aud.loss_aversion, 1000.0),
                    teach_min: Some(round_n(aud.teach_min, 100.0)),
                    play_time_min: Some(f64::from(aud.play_time_min)),
                };
                evaluate_cqr_ruleset(
                    model,
                    &c.axes,
                    &ai_in,
                    &aud_in,
                    Some(CqrUncertaintyOptions {
                        is_surrogate: avg_n == 0.0,
                        avg_n: Some(avg_n),
                        surrogate_bgg_ci90: None,
                        include_bridge_epistemic_sd: true,
                    }),
                )
                .map(Some)
                .with_context(|| format!("fail-loud CQR v3 pool evaluation for '{}'", c.key))
            })
            .collect::<Result<Vec<Option<CqrEvaluationOutput>>>>()?
    } else {
        vec![None; pool.len()]
    };
    let primary_bgg_by_ci: Vec<f64> = (0..pool.len())
        .map(|ci| cqr_by_ci[ci].map_or_else(|| aud_by_key[&pool[ci].key].coalition, |c| c.cqr_bgg))
        .collect();

    // Fit players=0 Audience ridge surrogates on entire Active Evaluation Pool (Rayon-parallel!)
    let aud_sparse_refs: Vec<&SparseRow> = pool.iter().map(|c| &c.sparse).collect();
    let aud_csr = pack_csr_matrix(&aud_sparse_refs, fp.dim);
    let aud_ses = vec![0.015f64; pool.len()];

    let mut aud_specs: Vec<(String, f64, Vec<f64>)> =
        Vec::with_capacity(12 + ctx.cohort_ids.len() * 2);
    if ctx.cqr_model.is_some() {
        aud_specs.push(("aud:cqrBgg".to_owned(), 0.6, primary_bgg_by_ci.clone()));
    }
    let push_aud = |specs: &mut Vec<(String, f64, Vec<f64>)>,
                    name: String,
                    sd: f64,
                    f: &dyn Fn(&RankedAudienceResult) -> f64| {
        let ys: Vec<f64> = pool.iter().map(|c| f(&aud_by_key[&c.key])).collect();
        specs.push((name, sd, ys));
    };
    push_aud(&mut aud_specs, "aud:coalition".to_owned(), 0.6, &|r| {
        r.coalition
    });
    push_aud(&mut aud_specs, "aud:coreBgg".to_owned(), 0.6, &|r| {
        r.core_bgg
    });
    push_aud(&mut aud_specs, "aud:addrBgg".to_owned(), 0.6, &|r| {
        r.addr_bgg
    });
    push_aud(&mut aud_specs, "aud:buyerBgg".to_owned(), 0.6, &|r| {
        r.buyer_bgg
    });
    push_aud(&mut aud_specs, "aud:churnPct".to_owned(), 6.0, &|r| {
        r.churn_pct
    });
    push_aud(&mut aud_specs, "aud:strategy24p".to_owned(), 0.6, &|r| {
        r.strategy_24p
    });
    push_aud(&mut aud_specs, "aud:social46p".to_owned(), 0.6, &|r| {
        r.social_46p
    });
    push_aud(&mut aud_specs, "aud:lossAversion".to_owned(), 0.15, &|r| {
        r.loss_aversion
    });
    push_aud(&mut aud_specs, "aud:teachMin".to_owned(), 2.0, &|r| {
        r.teach_min
    });
    push_aud(&mut aud_specs, "aud:weight".to_owned(), 0.5, &|r| r.weight);
    push_aud(&mut aud_specs, "aud:playTimeMin".to_owned(), 10.0, &|r| {
        f64::from(r.play_time_min)
    });
    for cid in ctx.cohort_ids {
        let ys_bgg: Vec<f64> = pool
            .iter()
            .map(|c| {
                aud_by_key[&c.key]
                    .cohorts
                    .iter()
                    .find(|(id, _, _)| id == cid)
                    .map_or(6.5, |x| x.1)
            })
            .collect();
        aud_specs.push((format!("aud:coh:{cid}:bgg"), 0.7, ys_bgg));
        let ys_ch: Vec<f64> = pool
            .iter()
            .map(|c| {
                aud_by_key[&c.key]
                    .cohorts
                    .iter()
                    .find(|(id, _, _)| id == cid)
                    .map_or(10.0, |x| x.2 * 100.0)
            })
            .collect();
        aud_specs.push((format!("aud:coh:{cid}:churn"), 8.0, ys_ch));
    }

    let aud_surrogates: Vec<SqliteSurrogateRow> = aud_specs
        .par_iter()
        .map(|(name, sd, ys)| {
            let fit = fit_weighted_ridge_sparse(&aud_csr, ys, &aud_ses, *sd, fp.main_end);
            let gm = if ys.is_empty() {
                0.0
            } else {
                ys.iter().sum::<f64>() / (ys.len() as f64)
            };
            SqliteSurrogateRow {
                players: 0,
                metric: name.clone(),
                dim: fit.dim as i32,
                n_obs: fit.n_obs as i32,
                tau2: fit.tau2,
                grand_mean: gm,
                beta_f32: pack_beta_f32(&fit.beta),
                cov_upper_f32: None,
            }
        })
        .collect();
    let t4_ms = t_stage4.elapsed().as_secs_f64() * 1000.0;

    // 5. Correlated Joint5 draws + per-board P(Pareto) and P(Top-4)
    let joint_draws: Vec<JointDrawTuple> = (0..pool.len())
        .into_par_iter()
        .map(|ci| {
            let cells = &post_and_slices[ci].0;
            let base_bgg = primary_bgg_by_ci[ci];
            let mut ai5d = vec![0.0f32; s_draws];
            let mut bggd = vec![0.0f32; s_draws];
            let mut j5d = vec![0.0f32; s_draws];
            let mut okd = vec![0u8; s_draws];
            for s in 0..s_draws {
                let mut sum_ai = 0.0f64;
                let mut sum_bd = 0.0f64;
                let mut all_ok = 1u8;
                for pc in &cells[..PRIMARY_PLAYERS.len()] {
                    sum_ai += f64::from(pc.pm_draws[s]);
                    sum_bd += f64::from(pc.bgg_delta_draws[s]);
                    if pc.ok_draws[s] == 0 {
                        all_ok = 0;
                    }
                }
                let ai5 = sum_ai / (PRIMARY_PLAYERS.len() as f64);
                let bgg = (base_bgg + sum_bd).clamp(3.0, 9.5);
                let bgg_norm = ((bgg - 3.0) * 20.0).clamp(0.0, 100.0);
                ai5d[s] = ai5 as f32;
                bggd[s] = bgg as f32;
                j5d[s] = (0.55 * ai5 + 0.45 * bgg_norm) as f32;
                okd[s] = all_ok;
            }
            (ai5d, bggd, j5d, okd)
        })
        .collect();

    let mut pareto_hits = vec![0u32; pool.len()];
    let mut top_k_hits = vec![0u32; pool.len()];
    let mut draw_ranks: Vec<(usize, f32, f32, f32)> = Vec::new();
    for &bd in active_boards {
        let bd_idxs: Vec<usize> = pool
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (c.board == bd && in_active_sweep[i]).then_some(i))
            .collect();
        for s in 0..s_draws {
            draw_ranks.clear();
            for &ci in &bd_idxs {
                if joint_draws[ci].3[s] == 1 && pool[ci].coherent {
                    draw_ranks.push((
                        ci,
                        joint_draws[ci].2[s],
                        joint_draws[ci].0[s],
                        joint_draws[ci].1[s],
                    ));
                }
            }
            draw_ranks.sort_by(|a, b| b.1.total_cmp(&a.1));
            for item in draw_ranks.iter().take(TOP_K_KITS) {
                top_k_hits[item.0] += 1;
            }
            draw_ranks.sort_by(|a, b| b.2.total_cmp(&a.2).then(b.3.total_cmp(&a.3)));
            let mut max_bgg = f32::NEG_INFINITY;
            for item in &draw_ranks {
                if item.3 > max_bgg {
                    pareto_hits[item.0] += 1;
                    max_bgg = item.3;
                }
            }
        }
    }

    let stats_per_cfg: Vec<CfgStat> = (0..pool.len())
        .into_par_iter()
        .map(|ci| {
            let cells = &post_and_slices[ci].0;
            let mut j_arr: Vec<f64> = joint_draws[ci].2.iter().map(|&x| f64::from(x)).collect();
            let mut ai_arr: Vec<f64> = joint_draws[ci].0.iter().map(|&x| f64::from(x)).collect();
            let mut bgg_arr: Vec<f64> = joint_draws[ci].1.iter().map(|&x| f64::from(x)).collect();
            j_arr.sort_by(f64::total_cmp);
            ai_arr.sort_by(f64::total_cmp);
            bgg_arr.sort_by(f64::total_cmp);

            let sf = s_draws as f64;
            let sf_m1 = (s_draws.saturating_sub(1).max(1)) as f64;
            let j_mean = j_arr.iter().sum::<f64>() / sf;
            let j_var = j_arr.iter().map(|&x| (x - j_mean).powi(2)).sum::<f64>() / sf_m1;
            let ai_mean = ai_arr.iter().sum::<f64>() / sf;
            let ai_var = ai_arr.iter().map(|&x| (x - ai_mean).powi(2)).sum::<f64>() / sf_m1;
            let prior_ai_mean = cells[..PRIMARY_PLAYERS.len()]
                .iter()
                .map(|c| c.prior_pm)
                .sum::<f64>()
                / (PRIMARY_PLAYERS.len() as f64);
            let p_gate_pass = joint_draws[ci].3.iter().map(|&x| f64::from(x)).sum::<f64>() / sf;

            let mut min_n = usize::MAX;
            let mut max_n = 0usize;
            let mut sum_n = 0usize;
            let mut next_p = 2usize;
            let mut best_sc = -1.0f64;
            for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
                let pc = &cells[pi];
                min_n = min_n.min(pc.n);
                max_n = max_n.max(pc.n);
                sum_n += pc.n;
                if pc.ec_n < cap_for_players(max_cell_n, p) {
                    let sc =
                        (pc.se_pm * pc.se_pm) / ((1.0 + (pc.n as f64) / 12.0) * COST_FACTOR[p]);
                    if sc > best_sc {
                        best_sc = sc;
                        next_p = p;
                    }
                }
            }

            let rk = rule_only_key(&pool[ci].axes);
            let mut rule_total_games = 0usize;
            let mut rule_has_wal_games = false;
            if let Some(pts) = measured_targets_by_rule.get(&rk) {
                for &(p_m, t_m) in pts {
                    if let Some(h) = ctx.lookup_measured_at(&pool[ci], p_m, t_m) {
                        let g_m = h.row.games_per_match.max(h.uncertainty.sym_games);
                        if g_m > 0 {
                            rule_has_wal_games = true;
                            rule_total_games += g_m;
                        }
                    }
                }
            }

            CfgStat {
                ci,
                j_mean,
                j_sd: j_var.sqrt(),
                j_ci90: [quantile(&j_arr, 0.05), quantile(&j_arr, 0.95)],
                j_ci95: [quantile(&j_arr, 0.025), quantile(&j_arr, 0.975)],
                ai_mean,
                prior_ai_mean,
                ai_se: ai_var.sqrt(),
                ai_ci90: [quantile(&ai_arr, 0.05), quantile(&ai_arr, 0.95)],
                ai_ci95: [quantile(&ai_arr, 0.025), quantile(&ai_arr, 0.975)],
                bgg_ci90: [quantile(&bgg_arr, 0.05), quantile(&bgg_arr, 0.95)],
                p_gate_pass,
                p_pareto: f64::from(pareto_hits[ci]) / sf,
                p_top_k: f64::from(top_k_hits[ci]) / sf,
                min_cell_n: min_n,
                max_cell_n: max_n,
                total_cell_games: sum_n,
                rule_has_wal_games,
                rule_total_games,
                next_target_p: next_p,
            }
        })
        .collect();

    Ok(AudienceStageOutput {
        aud_by_key,
        cqr_by_ci,
        primary_bgg_by_ci,
        aud_surrogates,
        stats_per_cfg,
        t4_ms,
    })
}
