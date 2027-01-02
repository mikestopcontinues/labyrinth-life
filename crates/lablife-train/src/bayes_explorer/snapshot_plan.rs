use super::snapshot_bgg::AudienceStageOutput;
use super::snapshot_mc::Stage3Output;
use super::snapshot_pool::ActivePoolStage;
use super::target_opt::{
    Stage25Context, Stage25Scratch, evaluate_config_target_opt, reconcile_target_curve_with_opt,
};
use super::types::{
    COST_FACTOR, CfgStat, PosteriorCell, RulesetTargetOpt, SYM_SCOUT_GATE_THRESHOLD, SnapshotCtx,
    TargetCurvePoint, WeightedCellCandidate, cap_for_players, is_pruned_scout_cell,
    is_pruned_scout_rule,
};
use lablife_audience::PlayerCountTelemetrySlice;
use lablife_lab::surrogate::{
    BoardId, CARRY_OVER_PER_BOARD, GridConfig, MAX_PERSISTED_SURROGATES, PRIMARY_PLAYERS,
    compute_hypervolume, rule_only_key,
};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub(super) struct PlanStageOutput {
    pub(super) frontier_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    pub(super) measured_equal_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    pub(super) all_exact_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    pub(super) unmeas_board_count: HashMap<BoardId, usize>,
    pub(super) u_eff_by_board: HashMap<BoardId, usize>,
    pub(super) avg_unmeas_equal_w: HashMap<BoardId, f64>,
    pub(super) has_any_eligible: bool,
    pub(super) cfg_acq_score: Vec<f64>,
    pub(super) cfg_front_score: Vec<f64>,
    pub(super) cfg_equal_score: Vec<f64>,
    pub(super) pareto_set: HashSet<usize>,
    pub(super) headline_board: BoardId,
    pub(super) headline_passing_len: usize,
    pub(super) pareto_hv: f64,
    pub(super) materialized_curves: HashMap<usize, [Vec<TargetCurvePoint>; 5]>,
    pub(super) to_persist: Vec<usize>,
}

/// Lazily materializes and reconciles full 1D target curves for a subset of pool config indices.
pub(super) fn materialize_and_reconcile_curves(
    cis: &[usize],
    pool: &[GridConfig],
    s25_ctx: &Stage25Context<'_>,
    n_t_global: usize,
    target_opts: &[RulesetTargetOpt],
    post_and_slices: &[([PosteriorCell; 5], Vec<PlayerCountTelemetrySlice>)],
    primary_bgg_by_ci: &[f64],
) -> HashMap<usize, [Vec<TargetCurvePoint>; 5]> {
    cis.par_iter()
        .map_init(
            || Stage25Scratch::new(n_t_global),
            |sc, &ci| {
                let c = &pool[ci];
                let (_, curves_opt) = evaluate_config_target_opt(s25_ctx, sc, c, true);
                let mut curves = curves_opt?;
                let cells = &post_and_slices[ci].0;
                let exact_base_bgg = primary_bgg_by_ci[ci];
                for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
                    reconcile_target_curve_with_opt(
                        &mut curves[pi],
                        target_opts[ci].optimal[p],
                        &cells[pi],
                        exact_base_bgg,
                    );
                }
                Some((ci, curves))
            },
        )
        .flatten()
        .collect()
}

/// Stages 6–8: Computes per-cell frontier & equalization acquisition weights (including target-axis
/// best-arm refinement), 2D Pareto frontier & hypervolume, carry-over elite updates, and the list of
/// persisted config indices.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_snapshot_plan(
    ctx: &SnapshotCtx<'_>,
    pool_stage: &ActivePoolStage,
    s25_ctx: &Stage25Context<'_>,
    n_t_global: usize,
    target_opts: &[RulesetTargetOpt],
    stage3: &Stage3Output,
    stage45: &AudienceStageOutput,
    carry_over_by_board: &mut HashMap<BoardId, Vec<String>>,
) -> PlanStageOutput {
    let pool = &pool_stage.pool;
    let in_active_sweep = &pool_stage.in_active_sweep;
    let active_boards = &ctx.space.boards;
    let max_cell_n = ctx.sweep_cfg.sampler.max_cell_n;
    let t_min = pool_stage.t_min;
    let t_max = pool_stage.t_max;
    let coarse_step = pool_stage.coarse_step;
    let stats_per_cfg = &stage45.stats_per_cfg;
    let post_and_slices = &stage3.post_and_slices;
    let primary_bgg_by_ci = &stage45.primary_bgg_by_ci;

    // Per-board incumbent 95% LCB (strictly scoped to the active sweep mask)
    let mut lcb_star: HashMap<BoardId, f64> = BoardId::ALL
        .into_iter()
        .map(|b| (b, f64::NEG_INFINITY))
        .collect();
    for s in stats_per_cfg {
        if !in_active_sweep[s.ci] {
            continue;
        }
        let bd = pool[s.ci].board;
        if pool[s.ci].coherent && s.p_gate_pass >= 0.8 && s.min_cell_n > 0 {
            let entry = lcb_star.entry(bd).or_insert(f64::NEG_INFINITY);
            if s.j_ci95[0] > *entry {
                *entry = s.j_ci95[0];
            }
        }
    }
    for &bd in active_boards {
        if !lcb_star[&bd].is_finite() {
            let best_l = stats_per_cfg
                .iter()
                .filter(|s| in_active_sweep[s.ci] && pool[s.ci].board == bd)
                .map(|s| s.j_ci90[0])
                .fold(f64::NEG_INFINITY, f64::max);
            lcb_star.insert(bd, if best_l.is_finite() { best_l } else { 70.0 });
        }
    }

    // 6. Per-cell frontier & tempered equalization weights (with 1.5x 5-count completion boost!)
    let mut frontier_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>> =
        BoardId::ALL.into_iter().map(|b| (b, Vec::new())).collect();
    let mut measured_equal_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>> =
        BoardId::ALL.into_iter().map(|b| (b, Vec::new())).collect();
    let mut all_exact_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>> =
        BoardId::ALL.into_iter().map(|b| (b, Vec::new())).collect();
    let mut raw_front_by_board: HashMap<BoardId, f64> =
        BoardId::ALL.into_iter().map(|b| (b, 0.0)).collect();
    let mut raw_equal_by_board: HashMap<BoardId, f64> =
        BoardId::ALL.into_iter().map(|b| (b, 0.0)).collect();
    let mut unmeas_eq_sum: HashMap<BoardId, f64> =
        BoardId::ALL.into_iter().map(|b| (b, 0.0)).collect();
    let mut unmeas_eq_cnt: HashMap<BoardId, usize> =
        BoardId::ALL.into_iter().map(|b| (b, 0)).collect();
    let mut uncapped_meas_cfgs: HashMap<BoardId, usize> =
        BoardId::ALL.into_iter().map(|b| (b, 0)).collect();

    let mut cfg_acq_score = vec![0.0f64; pool.len()];
    let mut cfg_front_score = vec![0.0f64; pool.len()];
    let mut cfg_equal_score = vec![0.0f64; pool.len()];

    // Lazily materialize + reconcile full 1D target curves ONLY for frontier configs (`cfg_front > 0`)
    // that actually inspect neighbor targets, avoiding ~670 MB of per-publish heap churn!
    let frontier_curve_cis: Vec<usize> = if t_max > t_min {
        stats_per_cfg
            .iter()
            .filter_map(|s| {
                if !in_active_sweep[s.ci] {
                    return None;
                }
                let bd = pool[s.ci].board;
                let cells = &post_and_slices[s.ci].0;
                if is_pruned_scout_rule(cells, s.p_gate_pass) {
                    return None;
                }
                let cfg_front = s.p_gate_pass
                    * ((s.j_ci95[1] - lcb_star[&bd] + 0.9).max(0.0)
                        + 2.0 * s.p_pareto * s.j_sd
                        + 1.5 * s.p_top_k * s.j_sd);
                (cfg_front > 0.0).then_some(s.ci)
            })
            .collect()
    } else {
        Vec::new()
    };
    let materialized_curves = materialize_and_reconcile_curves(
        &frontier_curve_cis,
        pool,
        s25_ctx,
        n_t_global,
        target_opts,
        post_and_slices,
        primary_bgg_by_ci,
    );

    for s in stats_per_cfg {
        // Hard invariant: GPU acquisition NEVER scores or samples configs outside the active mask.
        if !in_active_sweep[s.ci] {
            continue;
        }
        let c = &pool[s.ci];
        let c_arc = Arc::new(c.clone());
        let bd = c.board;
        let cells = &post_and_slices[s.ci].0;
        let is_meas_cfg = s.rule_has_wal_games;
        let rule_pruned = is_pruned_scout_rule(cells, s.p_gate_pass);
        let cfg_front = s.p_gate_pass
            * ((s.j_ci95[1] - lcb_star[&bd] + 0.9).max(0.0)
                + 2.0 * s.p_pareto * s.j_sd
                + 1.5 * s.p_top_k * s.j_sd);
        let mut has_uncapped_cell = false;
        for (pi, &p) in PRIMARY_PLAYERS.iter().enumerate() {
            let pc = &cells[pi];
            let cap_p = cap_for_players(max_cell_n, p);
            if pc.ec_n >= cap_p {
                continue;
            }
            if rule_pruned || is_pruned_scout_cell(pc) {
                continue;
            }
            has_uncapped_cell = true;
            let se_cost = pc.se_pm.max(0.15) / COST_FACTOR[p];
            let w_front = cfg_front * se_cost;
            let depth_decay = 1.0 / (1.0 + (pc.n as f64) / 12.0).powf(1.25);
            let completion_boost = if is_meas_cfg && pc.n == 0 && s.p_gate_pass >= 0.35 {
                1.5
            } else {
                1.0
            };
            let w_equal = depth_decay * se_cost * (0.25 + 0.75 * s.p_gate_pass) * completion_boost;

            *raw_front_by_board.entry(bd).or_insert(0.0) += w_front;
            *raw_equal_by_board.entry(bd).or_insert(0.0) += w_equal;
            if !is_meas_cfg {
                *unmeas_eq_sum.entry(bd).or_insert(0.0) += w_equal;
                *unmeas_eq_cnt.entry(bd).or_insert(0) += 1;
            }
            let cand = WeightedCellCandidate {
                cfg: Arc::clone(&c_arc),
                p,
                target: c.targets_by_p[p],
                p_ok: pc.p_ok,
                w_front,
                w_equal,
            };
            if let Some(v) = all_exact_by_board.get_mut(&bd) {
                v.push(cand.clone());
            }
            if w_front > 0.0
                && let Some(v) = frontier_by_board.get_mut(&bd)
            {
                v.push(cand.clone());
            }
            if is_meas_cfg
                && w_equal > 0.0
                && let Some(v) = measured_equal_by_board.get_mut(&bd)
            {
                v.push(cand);
            }

            // Decoupled target-axis best-arm + trust-region outward exploration:
            // For frontier / competitive configs, also offer ±1 integer peak neighbors AND
            // ±coarse_step outward probes from the config's current measured target span,
            // gated strictly by UCB > LCB(T*) so clearly inferior extreme targets get 0 games!
            if cfg_front > 0.0
                && t_max > t_min
                && let Some(curves) = materialized_curves.get(&s.ci)
            {
                let opt_t = c.targets_by_p[p];
                let curve_p = &curves[pi];
                let opt_idx = (opt_t - t_min) as usize;
                let pt_opt = &curve_p[opt_idx];
                // Compute measured target span PER CONFIG (never globally per board!) so outward
                // target probes stay active across every frontier ruleset!
                let rk_c = rule_only_key(&c.axes);
                let (mut span_lo, mut span_hi) = (opt_t, opt_t);
                if let Some(pts) = pool_stage.measured_targets_by_rule.get(&rk_c) {
                    let mut first = true;
                    for &(mp, mt) in pts {
                        if mp == p && mt >= t_min && mt <= t_max {
                            if first {
                                span_lo = mt;
                                span_hi = mt;
                                first = false;
                            } else {
                                span_lo = span_lo.min(mt);
                                span_hi = span_hi.max(mt);
                            }
                        }
                    }
                }
                let mut alt_ts: Vec<i16> = Vec::with_capacity(4);
                if opt_t > t_min {
                    alt_ts.push(opt_t - 1);
                }
                if opt_t < t_max {
                    alt_ts.push(opt_t + 1);
                }
                if span_lo > t_min {
                    alt_ts.push((span_lo - coarse_step).max(t_min));
                }
                if span_hi < t_max {
                    alt_ts.push((span_hi + coarse_step).min(t_max));
                }
                alt_ts.sort_unstable();
                alt_ts.dedup();
                for t_alt in alt_ts {
                    if t_alt == opt_t {
                        continue;
                    }
                    let pt_alt = &curve_p[(t_alt - t_min) as usize];
                    if pt_alt.ec_n >= cap_p {
                        continue;
                    }
                    if pt_alt.sym_n > 0
                        && pt_alt.ec_n == 0
                        && pt_alt.p_ok < SYM_SCOUT_GATE_THRESHOLD
                    {
                        continue;
                    }
                    let ucb_alt = pt_alt.joint_p + 1.645 * pt_alt.se;
                    let lcb_opt = pt_opt.joint_p - 1.28 * pt_opt.se;
                    let gap = ucb_alt - lcb_opt;
                    if gap <= 0.0 || pt_alt.p_ok < 0.15 {
                        continue;
                    }
                    let alt_se_cost = pt_alt.se.max(0.20) / COST_FACTOR[p];
                    let alt_front = 0.45 * cfg_front * (gap / (gap + 1.5)) * alt_se_cost;
                    *raw_front_by_board.entry(bd).or_insert(0.0) += alt_front;
                    // Keep target-curve refinement strictly inside the `alpha` frontier budget
                    // so `(1 - alpha)` equalization stays dedicated to unmeasured rulesets!
                    let alt_cand = WeightedCellCandidate {
                        cfg: Arc::clone(&c_arc),
                        p,
                        target: t_alt,
                        p_ok: pt_alt.p_ok,
                        w_front: alt_front,
                        w_equal: 0.0,
                    };
                    if let Some(v) = all_exact_by_board.get_mut(&bd) {
                        v.push(alt_cand.clone());
                    }
                    if let Some(v) = frontier_by_board.get_mut(&bd) {
                        v.push(alt_cand);
                    }
                }
            }
        }
        if is_meas_cfg && has_uncapped_cell {
            *uncapped_meas_cfgs.entry(bd).or_insert(0) += 1;
        }
    }

    let alpha = ctx.sweep_cfg.sampler.frontier_alpha.clamp(0.0, 1.0);
    for &bd in active_boards {
        let rf = raw_front_by_board[&bd];
        let re = raw_equal_by_board[&bd];
        let bw = ctx.board_weights.get(&bd).copied().unwrap_or(0.25);
        for cand in &all_exact_by_board[&bd] {
            let f_norm = if rf > 0.0 { cand.w_front / rf } else { 0.0 };
            let e_norm = if re > 0.0 { cand.w_equal / re } else { 0.0 };
            let blended = bw * (alpha * f_norm + (1.0 - alpha) * e_norm);
            cfg_acq_score[cand.cfg.idx] += blended * 1000.0;
            cfg_front_score[cand.cfg.idx] += alpha * f_norm;
            cfg_equal_score[cand.cfg.idx] += (1.0 - alpha) * e_norm;
        }
    }

    let mut unmeas_board_count = HashMap::new();
    let mut u_eff_by_board = HashMap::new();
    let mut avg_unmeas_equal_w = HashMap::new();
    let mut has_any_eligible = false;
    for &bd in active_boards {
        let m_cnt = pool_stage.measured_keys_by_board[&bd].len();
        let u_cnt = ctx.space.per_board_total.saturating_sub(m_cnt);
        let u_eff = u_cnt.min(((0.6 * (uncapped_meas_cfgs[&bd] as f64)).round() as usize).max(400));
        let avg_w = if unmeas_eq_cnt[&bd] > 0 {
            unmeas_eq_sum[&bd] / (unmeas_eq_cnt[&bd] as f64)
        } else {
            1.5
        };
        unmeas_board_count.insert(bd, u_cnt);
        u_eff_by_board.insert(bd, u_eff);
        avg_unmeas_equal_w.insert(bd, avg_w);
        if u_cnt > 0 || !all_exact_by_board[&bd].is_empty() {
            has_any_eligible = true;
        }
    }

    // 7. O(M log M) 2D Pareto Sweep per active board (so non-Open boards also get Pareto markers!)
    let headline_board = if active_boards.contains(&BoardId::Open) {
        BoardId::Open
    } else {
        active_boards[0]
    };
    let mut pareto_set: HashSet<usize> = HashSet::new();
    let mut headline_passing_len = 0usize;
    let mut pareto_hv = 0.0f64;
    for &bd in active_boards {
        let mut bd_passing: Vec<&CfgStat> = stats_per_cfg
            .iter()
            .filter(|s| {
                in_active_sweep[s.ci]
                    && pool[s.ci].board == bd
                    && pool[s.ci].coherent
                    && s.p_gate_pass >= 0.5
            })
            .collect();
        bd_passing.sort_by(|a, b| {
            b.ai_mean
                .total_cmp(&a.ai_mean)
                .then_with(|| primary_bgg_by_ci[b.ci].total_cmp(&primary_bgg_by_ci[a.ci]))
        });
        let mut hv_points: Vec<(f64, f64)> = Vec::new();
        let mut max_bgg = f64::NEG_INFINITY;
        for pt in &bd_passing {
            let bgg = primary_bgg_by_ci[pt.ci];
            if bgg > max_bgg {
                pareto_set.insert(pt.ci);
                max_bgg = bgg;
                if bd == headline_board {
                    hv_points.push((pt.ai_mean, ((bgg - 3.0) * 20.0).clamp(0.0, 100.0)));
                }
            }
        }
        if bd == headline_board {
            headline_passing_len = bd_passing.len();
            // Reference `(60.0, 70.0)` reflects the fresh v13 epoch shift (`score_cell_ai` mean 81.3 -> 73.0).
            pareto_hv = compute_hypervolume(&hv_points, 60.0, 70.0);
        }
    }

    // 8. Select rows to persist (ALL WAL-measured rulesets + Top 2,500 surrogates) & update carry-over elites
    let measured_indices: Vec<usize> = stats_per_cfg
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| s.rule_has_wal_games.then_some(idx))
        .collect();
    let mut unmeasured_indices: Vec<usize> = stats_per_cfg
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| (!s.rule_has_wal_games && in_active_sweep[s.ci]).then_some(idx))
        .collect();

    for &bd in active_boards {
        let mut bd_u: Vec<usize> = unmeasured_indices
            .iter()
            .copied()
            .filter(|&idx| pool[stats_per_cfg[idx].ci].board == bd)
            .collect();
        // Rank unmeasured carry-over elites by `j_ci90[1]` (UCB) so high-uncertainty promising
        // interaction regions survive across probes instead of collapsing to point mean!
        bd_u.sort_by(|&a, &b| {
            let sa = &stats_per_cfg[a];
            let sb = &stats_per_cfg[b];
            usize::from(pareto_set.contains(&sb.ci))
                .cmp(&usize::from(pareto_set.contains(&sa.ci)))
                .then_with(|| sb.j_ci90[1].total_cmp(&sa.j_ci90[1]))
        });
        carry_over_by_board.insert(
            bd,
            bd_u.into_iter()
                .take(CARRY_OVER_PER_BOARD)
                .map(|idx| pool[stats_per_cfg[idx].ci].key.clone())
                .collect(),
        );
    }

    if unmeasured_indices.len() > MAX_PERSISTED_SURROGATES {
        unmeasured_indices.sort_by(|&a, &b| {
            let sa = &stats_per_cfg[a];
            let sb = &stats_per_cfg[b];
            usize::from(pareto_set.contains(&sb.ci))
                .cmp(&usize::from(pareto_set.contains(&sa.ci)))
                .then_with(|| sb.j_ci90[1].total_cmp(&sa.j_ci90[1]))
        });
        unmeasured_indices.truncate(MAX_PERSISTED_SURROGATES);
    }

    let mut to_persist: Vec<usize> =
        Vec::with_capacity(measured_indices.len() + unmeasured_indices.len());
    to_persist.extend_from_slice(&measured_indices);
    to_persist.extend_from_slice(&unmeasured_indices);

    PlanStageOutput {
        frontier_by_board,
        measured_equal_by_board,
        all_exact_by_board,
        unmeas_board_count,
        u_eff_by_board,
        avg_unmeas_equal_w,
        has_any_eligible,
        cfg_acq_score,
        cfg_front_score,
        cfg_equal_score,
        pareto_set,
        headline_board,
        headline_passing_len,
        pareto_hv,
        materialized_curves,
        to_persist,
    }
}
