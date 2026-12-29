use super::types::{SnapshotCtx, cell_has_skill_data};
use lablife_lab::surrogate::{
    BoardId, EXACT_ENUM_THRESHOLD, FeaturePlanSpec, GridConfig, Mulberry32, NEIGHBOR_CAP_PER_BOARD,
    NEIGHBOR_LEADERS_PER_BOARD, PROBE_TOTAL_BUDGET, rule_only_key,
};
use std::collections::{HashMap, HashSet};

pub(super) struct ActivePoolStage {
    pub(super) fp_owned: FeaturePlanSpec,
    pub(super) is_lazy_mode: bool,
    pub(super) total_cartesian: usize,
    pub(super) t_min: i16,
    pub(super) t_max: i16,
    pub(super) coarse_step: i16,
    pub(super) measured_targets_by_rule: HashMap<String, Vec<(usize, i16)>>,
    pub(super) measured_keys_by_board: HashMap<BoardId, HashSet<String>>,
    pub(super) pool: Vec<GridConfig>,
}

/// Stage 1: Builds the active evaluation pool (1 row per unique ruleset) plus the WAL
/// feature-plan expansion and per-rule measured target index.
#[allow(clippy::if_not_else)]
pub(super) fn build_active_pool(
    ctx: &SnapshotCtx<'_>,
    carry_over_by_board: &HashMap<BoardId, Vec<String>>,
) -> ActivePoolStage {
    let total_cartesian = ctx.space.total_configs;
    let is_lazy_mode = total_cartesian > EXACT_ENUM_THRESHOLD;
    // Expand FeaturePlanSpec with any extra historical categorical values present in WAL
    // while keeping `space`'s active axis[0] as reference so historical WAL rows NEVER alias
    // onto the active baseline!
    let fp_owned = ctx
        .space
        .expand_feature_plan_for_wal(ctx.measured.values().map(|h| &h.row.axes));
    let active_boards = &ctx.space.boards;
    let mut pool_rng = Mulberry32::new(
        0x27d4_eb2fu32 ^ ((ctx.iteration.wrapping_add(1) as u32).wrapping_mul(2_246_822_519)),
    );

    // Pre-index measured targets per `rule_only_key`
    let t_min = ctx.space.target_range.min;
    let t_max = ctx.space.target_range.max;
    let coarse_step = ctx.space.target_range.coarse_step;
    let mut measured_targets_by_rule: HashMap<String, Vec<(usize, i16)>> = HashMap::new();
    for h in ctx.measured.values() {
        if h.row.games_per_match == 0 && h.uncertainty.sym_games == 0 {
            continue;
        }
        let p = h.row.players.clamp(2, 6);
        let t = h.row.target;
        let rk = rule_only_key(&h.row.axes);
        measured_targets_by_rule.entry(rk).or_default().push((p, t));
    }

    let mut pool_map: HashMap<String, GridConfig> = HashMap::new();
    let mut pool_keys_set: HashSet<String> = HashSet::new();
    let mut measured_keys_by_board: HashMap<BoardId, HashSet<String>> = BoardId::ALL
        .into_iter()
        .map(|b| (b, HashSet::new()))
        .collect();

    if !is_lazy_mode {
        for c in ctx.space.enumerate_all() {
            if measured_targets_by_rule.contains_key(&rule_only_key(&c.axes))
                && let Some(s) = measured_keys_by_board.get_mut(&c.board)
            {
                s.insert(c.key.clone());
            }
            pool_keys_set.insert(c.key.clone());
            pool_map.insert(c.key.clone(), c);
        }
    } else {
        let active_measured = ctx
            .space
            .find_active_measured_configs(ctx.measured.values().map(|c| &c.row));
        for c in &active_measured {
            if let Some(s) = measured_keys_by_board.get_mut(&c.board) {
                s.insert(c.key.clone());
            }
            pool_keys_set.insert(c.key.clone());
            pool_map.insert(c.key.clone(), c.clone());
        }

        // Carry-over elite pool
        for &bd in active_boards {
            if let Some(keys) = carry_over_by_board.get(&bd) {
                for k in keys {
                    if pool_keys_set.contains(k) {
                        continue;
                    }
                    if let Some(parsed) = ctx.space.parse_active_key(k)
                        && parsed.board == bd
                    {
                        pool_keys_set.insert(parsed.key.clone());
                        pool_map.insert(parsed.key.clone(), parsed);
                    }
                }
            }
        }

        // 1-edit neighbors of Top-24 measured leaders per board (ranked by best target per `p`,
        // filtered to same board, and round-robin budgeted across all 24 leaders!)
        for &bd in active_boards {
            let mut bd_meas: Vec<(&GridConfig, f64)> = active_measured
                .iter()
                .filter(|c| c.board == bd)
                .map(|c| {
                    let rk = rule_only_key(&c.axes);
                    let mut best_by_p = [None::<f64>; 5];
                    if let Some(pts) = measured_targets_by_rule.get(&rk) {
                        for &(p, t) in pts {
                            if let Some(h) = ctx.lookup_measured_at(c, p, t)
                                && cell_has_skill_data(h)
                                && h.row.hard_gate_passed
                            {
                                let pi = p - 2;
                                let pm = f64::from(h.row.pareto_mean);
                                best_by_p[pi] = Some(best_by_p[pi].map_or(pm, |prev| prev.max(pm)));
                            }
                        }
                    }
                    let mut sum = 0.0f64;
                    let mut cnt = 0usize;
                    for b in best_by_p.into_iter().flatten() {
                        sum += b;
                        cnt += 1;
                    }
                    // Slight coverage bonus so 4-player-count champions outrank noisy 1-cell scouts
                    let score = if cnt > 0 {
                        (sum / (cnt as f64)) - 1.5 * ((4 - cnt.min(4)) as f64)
                    } else {
                        0.0
                    };
                    (c, score)
                })
                .collect();
            bd_meas.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut leader_iters: Vec<std::vec::IntoIter<GridConfig>> = bd_meas
                .into_iter()
                .take(NEIGHBOR_LEADERS_PER_BOARD)
                .map(|(leader, _)| {
                    ctx.space
                        .one_edit_neighbors(leader)
                        .into_iter()
                        .filter(|nb| nb.board == bd)
                        .collect::<Vec<_>>()
                        .into_iter()
                })
                .collect();
            let mut added = 0usize;
            loop {
                let mut progressed = false;
                for it in &mut leader_iters {
                    if added >= NEIGHBOR_CAP_PER_BOARD {
                        break;
                    }
                    for nb in it.by_ref() {
                        if pool_keys_set.insert(nb.key.clone()) {
                            pool_map.insert(nb.key.clone(), nb);
                            added += 1;
                            progressed = true;
                            break;
                        }
                    }
                }
                if !progressed || added >= NEIGHBOR_CAP_PER_BOARD {
                    break;
                }
            }
        }

        // Fresh stratified random probe
        for &bd in active_boards {
            let bw = ctx.board_weights.get(&bd).copied().unwrap_or(0.25);
            let probe_target = ((PROBE_TOTAL_BUDGET as f64 * bw).round() as usize).max(80);
            let mut added = 0usize;
            while added < probe_target {
                let Some(c) = ctx
                    .space
                    .sample_unmeasured(bd, &pool_keys_set, &mut pool_rng)
                else {
                    break;
                };
                pool_keys_set.insert(c.key.clone());
                pool_map.insert(c.key.clone(), c);
                added += 1;
            }
        }
    }

    let mut pool: Vec<GridConfig> = pool_map.into_values().collect();
    pool.sort_by(|a, b| a.key.cmp(&b.key));
    for (i, c) in pool.iter_mut().enumerate() {
        c.idx = i;
    }

    ActivePoolStage {
        fp_owned,
        is_lazy_mode,
        total_cartesian,
        t_min,
        t_max,
        coarse_step,
        measured_targets_by_rule,
        measured_keys_by_board,
        pool,
    }
}
