use super::types::{SnapshotCtx, cell_has_skill_data};
use lablife_audience::{RulesetAxes, try_build_ruleset_from_axes};
use lablife_lab::surrogate::{
    BoardId, EXACT_ENUM_THRESHOLD, FeaturePlanSpec, GridConfig, Mulberry32, NEIGHBOR_CAP_PER_BOARD,
    NEIGHBOR_LEADERS_PER_BOARD, NormalizedAxes, PROBE_TOTAL_BUDGET, SparseRow, TargetRangeConfig,
    format_decoupled_label, full_key, rule_only_key,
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
    /// Parallel to `pool` (`in_active_sweep[c.idx]`): `true` iff `c` belongs to the current
    /// `sweep-config.json` mask; `false` for historically measured configs retained solely so
    /// published evidence in `mp-sweep.sqlite` never disappears when options are unchecked.
    pub(super) in_active_sweep: Vec<bool>,
}

fn sk_slug_for_axes(n: &NormalizedAxes<'_>) -> String {
    let sm_slug = match n.sanctuary_mode {
        "self-or-perim" => "sr",
        "self-and-perim" => "sp",
        "card-only" => "co",
        "self-or-card" => "sc",
        "self-and-card" => "ac",
        _ => "nn",
    };
    let lk_slug = match n.luck {
        "draw3-keep3" => "d3",
        "draw2-keep3" => "d2",
        "replace-hand" => "rh",
        _ => "ls",
    };
    let ph_slug = match n.philosophy_mode {
        "discard-blind-top" => "pb",
        "discard-draw2-pick1" => "p2",
        "discard-draw1-hand" => "p1",
        "keep-goal-hand" => "pk",
        _ => "ps",
    };
    match n.sanctuary_slot {
        "none" => format!("{lk_slug}-{ph_slug}-none"),
        "know-how" => format!("{lk_slug}-{ph_slug}-kh-{sm_slug}"),
        "luck" => format!("lk-{ph_slug}-{sm_slug}"),
        "philosophy" => format!("ph-{lk_slug}-{sm_slug}"),
        _ => format!("{lk_slug}-{ph_slug}-{}", n.sanctuary_slot),
    }
}

fn extra_slug_for_axes(n: &NormalizedAxes<'_>) -> String {
    let mut s = String::new();
    if n.fresh_hex == "once-per-turn" {
        s.push_str("-fh1");
    }
    match n.goal_swap {
        "draw2-pick1" => s.push_str("-gd2"),
        "draw1-pick-hand" => s.push_str("-gd1"),
        _ => {}
    }
    match n.stealth_mode {
        "white-or-same-card" => s.push_str("-sws"),
        "same-card-only" => s.push_str("-ssc"),
        "local-teleport" => s.push_str("-slt"),
        _ => {}
    }
    match n.charm_mode {
        "peek-and-swap" => s.push_str("-cps"),
        "flip-and-peek" => s.push_str("-cfp"),
        _ => {}
    }
    match n.chapters_mode {
        "midlife-50" => s.push_str("-c50"),
        "late-twist-66" => s.push_str("-c66"),
        "three-act-33-66" => s.push_str("-c33"),
        _ => {}
    }
    match n.side_hustle_mode {
        "luck-only" => s.push_str("-shl"),
        "know-how-only" => s.push_str("-shk"),
        "greed-only" => s.push_str("-shg"),
        _ => {}
    }
    if n.greed_reinvention == "on" {
        s.push_str("-gr");
    }
    s
}

pub(super) fn make_historical_grid_config(
    raw_axes: &RulesetAxes,
    target_range: TargetRangeConfig,
) -> Option<GridConfig> {
    let norm = NormalizedAxes::from_axes(raw_axes);
    let board = BoardId::from_str_opt(norm.board)?;
    let axes = norm.into_key_ruleset_axes();
    let ruleset = try_build_ruleset_from_axes(&axes).ok()?;
    let mut targets_by_p = [0i16; 7];
    for (p, def) in [(2, 24), (3, 20), (4, 18), (5, 16), (6, 15)] {
        targets_by_p[p] = def.clamp(target_range.min, target_range.max);
    }
    let hm_slug = if norm.hazard_move == "stop" {
        "st"
    } else {
        "rc"
    };
    let sk_slug = sk_slug_for_axes(&norm);
    let extra_slug = extra_slug_for_axes(&norm);
    let id = format!(
        "mp-{}-{hm_slug}-{sk_slug}-{}{extra_slug}-opt",
        board.as_str(),
        norm.command,
    );
    let target_seg = "opt".to_owned();
    let key = full_key(&axes, &target_seg);
    let label = format_decoupled_label(&axes, board, &targets_by_p);
    // `sparse` is populated right after Stage 2.5 once `targets_by_p` is finalized against `fp_owned`.
    Some(GridConfig {
        idx: 0,
        id,
        key,
        label,
        board,
        ladder_id: target_seg.clone(),
        target_seg,
        targets_by_p,
        coherent: true,
        axes,
        ruleset,
        sparse: SparseRow {
            idx: Vec::new(),
            val: Vec::new(),
        },
    })
}

/// Stage 1: Builds the active evaluation pool (1 row per unique ruleset) plus all historically
/// skill-measured configs (`cell_has_skill_data`) outside the active `sweep-config.json` mask
/// (marked `in_active_sweep = false` so downstream acquisition strictly ignores them while
/// `mp-sweep.sqlite` retains real evidence without bloating on 0-skill Sym micro-scouts).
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

    // Pre-index measured targets (all WAL cells for surrogate fitting and active targeting)
    // and one representative `RulesetAxes` per skill-measured rule (`cell_has_skill_data`).
    let t_min = ctx.space.target_range.min;
    let t_max = ctx.space.target_range.max;
    let coarse_step = ctx.space.target_range.coarse_step;
    let mut measured_targets_by_rule: HashMap<String, Vec<(usize, i16)>> = HashMap::new();
    let mut rep_axes_by_rule: HashMap<String, &RulesetAxes> = HashMap::new();
    for h in ctx.measured.values() {
        if h.row.games_per_match == 0 && h.uncertainty.sym_games == 0 {
            continue;
        }
        let p = h.row.players.clamp(2, 6);
        let t = h.row.target;
        let rk = rule_only_key(&h.row.axes);
        if cell_has_skill_data(h) {
            rep_axes_by_rule.entry(rk.clone()).or_insert(&h.row.axes);
        }
        measured_targets_by_rule.entry(rk).or_default().push((p, t));
    }

    let mut pool_map: HashMap<String, GridConfig> = HashMap::new();
    let mut pool_keys_set: HashSet<String> = HashSet::new();
    let mut active_keys_set: HashSet<String> = HashSet::new();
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
            active_keys_set.insert(c.key.clone());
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
            active_keys_set.insert(c.key.clone());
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
                        active_keys_set.insert(parsed.key.clone());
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
                            active_keys_set.insert(nb.key.clone());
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
                active_keys_set.insert(c.key.clone());
                pool_keys_set.insert(c.key.clone());
                pool_map.insert(c.key.clone(), c);
                added += 1;
            }
        }
    }

    // Retain 100% of real skill-measured historical configs (`cell_has_skill_data`) outside the
    // active sweep mask. Inactive Sym-only 0-skill micro-scouts stay out of `pool` and
    // `mp-sweep.sqlite` (`option_perf` ignores them and `fit_surrogate_stage` trains directly on
    // 100% of `ctx.measured`), keeping live publishes and SQLite compact. Active Sym-only scouts
    // already enter via `enumerate_all` / `find_active_measured_configs` because
    // `effective_games() == sym.max(ec).max(cp)`.
    let mut skipped_historical = 0usize;
    for (rk, rep_ax) in rep_axes_by_rule {
        let key = format!("{rk}|opt");
        if pool_keys_set.contains(&key) {
            continue;
        }
        if let Some(hist_cfg) = make_historical_grid_config(rep_ax, ctx.space.target_range) {
            pool_keys_set.insert(hist_cfg.key.clone());
            pool_map.insert(hist_cfg.key.clone(), hist_cfg);
        } else {
            skipped_historical += 1;
        }
    }
    if skipped_historical > 0 {
        eprintln!(
            "[iter {}] WARNING: skipped {skipped_historical} historically measured ruleset(s) failing v13 coherence/board parsing",
            ctx.iteration
        );
    }

    let mut pool: Vec<GridConfig> = pool_map.into_values().collect();
    pool.sort_by(|a, b| a.key.cmp(&b.key));
    let mut in_active_sweep = Vec::with_capacity(pool.len());
    for (i, c) in pool.iter_mut().enumerate() {
        c.idx = i;
        in_active_sweep.push(active_keys_set.contains(&c.key));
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
        in_active_sweep,
    }
}
