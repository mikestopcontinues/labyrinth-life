use super::keys::{
    effective_deck_exhaustion, effective_fresh_hex, effective_goal_swap, effective_know_how,
    effective_move_steps, effective_power_use, read_axis_for_interaction,
};
use super::types::{
    FeatureInteractionSpec, FeaturePlanSpec, PLAYERS, SparseRow, TargetRangeConfig,
    TargetSlopeInteractionSpec,
};
use lablife_audience::RulesetAxes;
use lablife_core::AxisId;
use std::collections::{BTreeMap, HashSet};


/// Canonical per-player-count center targets `[0, 0, 24, 20, 18, 16, 15]` for cell-specific `z_p`.
pub const CANON_TARGET_BY_P: [f64; 7] = [0.0, 0.0, 24.0, 20.0, 18.0, 16.0, 15.0];

/// Precomputed target-independent rule features for a ruleset `ax`, enabling ultra-fast
/// 21-target curve evaluation across `target_min..=target_max` with zero redundant string matching.
#[derive(Debug, Clone)]
pub struct RuleBaseFeatures {
    /// Nonzero rule main-effect & Rule×Rule interaction column indices (all with value `1.0`).
    pub static_ones: Vec<u16>,
    /// Active Rule×Target slope interaction column indices (multiplied by `z_p` at evaluation time).
    pub active_slope_cols: Vec<u16>,
    /// Column index of linear target slope `z_p` (`target_basis_start`).
    pub z_col: u16,
    /// Column index of first RBF knot (`z_col + 1`).
    pub rbf_start_col: u16,
}

#[must_use]
pub fn precompute_rule_base(spec: &FeaturePlanSpec, ax: &RulesetAxes) -> RuleBaseFeatures {
    let mut static_ones = Vec::with_capacity(18);
    static_ones.push(0u16);
    let mut col = 1usize;

    let mut push_one_hot = |list: &[String], actual: &str| {
        if let Some(pos) = list.iter().position(|s| s == actual) {
            static_ones.push((col + pos) as u16);
        }
        col += list.len();
    };

    let sk_key = format!(
        "{}|{}|{}",
        ax.sanctuary_slot,
        ax.sanctuary_mode,
        effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
    );
    let deck_key = effective_deck_exhaustion(&ax.deck_exhaustion);
    let ms_key = effective_move_steps(&ax.move_steps);
    let pu_key = effective_power_use(&ax.power_use);
    let fh_key = effective_fresh_hex(&ax.fresh_hex);
    let gs_key = effective_goal_swap(&ax.void_rule, &ax.goal_swap);

    push_one_hot(&spec.boards, &ax.board);
    push_one_hot(&spec.turns, &ax.turn_order);
    push_one_hot(&spec.hazards, &ax.hazards);
    push_one_hot(&spec.voids, &ax.void_rule);
    push_one_hot(&spec.hmoves, &ax.hazard_move);
    push_one_hot(&spec.lucks, &ax.luck);
    push_one_hot(&spec.sks, &sk_key);
    push_one_hot(&spec.cmds, &ax.command);
    push_one_hot(&spec.decks, deck_key);
    push_one_hot(&spec.ladders, "");
    push_one_hot(&spec.move_steps, ms_key);
    push_one_hot(&spec.power_uses, pu_key);
    push_one_hot(&spec.fresh_hexes, fh_key);
    push_one_hot(&spec.goal_swaps, gs_key);

    let z_col = col as u16;
    if spec.use_cont_target {
        col += 1;
    }
    let rbf_start_col = col as u16;
    col += spec.target_rbf_knots.len();
    debug_assert_eq!(col, spec.main_end);

    for (i, it) in spec.interactions.iter().enumerate() {
        if read_axis_for_interaction(ax, &it.a_axis) == it.a_val
            && read_axis_for_interaction(ax, &it.b_axis) == it.b_val
        {
            static_ones.push((col + i) as u16);
        }
    }
    col += spec.interactions.len();

    let mut active_slope_cols = Vec::with_capacity(6);
    for (i, it) in spec.target_slope_interactions.iter().enumerate() {
        if read_axis_for_interaction(ax, &it.axis) == it.val {
            active_slope_cols.push((col + i) as u16);
        }
    }

    RuleBaseFeatures {
        static_ones,
        active_slope_cols,
        z_col,
        rbf_start_col,
    }
}

#[inline]
#[must_use]
pub fn standardized_target_z(spec: &FeaturePlanSpec, players: usize, target_p: i16) -> f64 {
    let scale = spec.cont_target_scale.max(1.0);
    ((f64::from(target_p) - CANON_TARGET_BY_P[players.clamp(2, 6)]) / scale).clamp(-3.0, 3.0)
}

#[must_use]
pub fn eval_feature_sparse_from_base(
    spec: &FeaturePlanSpec,
    base: &RuleBaseFeatures,
    players: usize,
    target_p: i16,
) -> SparseRow {
    let cap = base.static_ones.len()
        + usize::from(spec.use_cont_target)
        + spec.target_rbf_knots.len()
        + base.active_slope_cols.len();
    let mut idx = Vec::with_capacity(cap);
    let mut val = Vec::with_capacity(cap);
    for &c in &base.static_ones {
        if c < base.z_col {
            idx.push(c);
            val.push(1.0);
        }
    }
    let z = standardized_target_z(spec, players, target_p);
    if spec.use_cont_target && z.abs() > 1e-9 {
        idx.push(base.z_col);
        val.push(z);
    }
    let ls = spec.target_rbf_length_scale.max(0.25);
    let inv_2ls2 = 0.5 / (ls * ls);
    let rbf_coord = if spec.target_rbf_in_z_space {
        z
    } else {
        f64::from(target_p)
    };
    for (k, &knot) in spec.target_rbf_knots.iter().enumerate() {
        let d = rbf_coord - knot;
        let bump = (-d * d * inv_2ls2).exp();
        if bump > 1e-9 {
            idx.push(base.rbf_start_col + (k as u16));
            val.push(bump);
        }
    }
    for &c in &base.static_ones {
        if c >= base.z_col {
            idx.push(c);
            val.push(1.0);
        }
    }
    if z.abs() > 1e-9 {
        for &c in &base.active_slope_cols {
            idx.push(c);
            val.push(z);
        }
    }
    SparseRow { idx, val }
}

/// Evaluates `FeaturePlanSpec` v2 features for ANY cell `(ax, players, target_p)` using bounded
/// Gaussian RBF knots + clamped linear `z_p` + Rule×`z_p` slope interactions.
#[must_use]
pub fn eval_feature_sparse_for_cell(
    spec: &FeaturePlanSpec,
    ax: &RulesetAxes,
    players: usize,
    target_p: i16,
) -> SparseRow {
    let base = precompute_rule_base(spec, ax);
    eval_feature_sparse_from_base(spec, &base, players, target_p)
}

/// Evaluates 5-player-count averaged `FeaturePlanSpec` v2 features for a ruleset at `targets_by_p`
/// (used for `players = 0` Audience ridge surrogates and config-level D-optimal leverage).
#[must_use]
pub fn eval_feature_sparse_avg(
    spec: &FeaturePlanSpec,
    ax: &RulesetAxes,
    targets_by_p: &[i16; 7],
) -> SparseRow {
    let base = precompute_rule_base(spec, ax);
    let mut z_sum = 0.0;
    let mut rbf_sums = vec![0.0f64; spec.target_rbf_knots.len()];
    let ls = spec.target_rbf_length_scale.max(0.25);
    let inv_2ls2 = 0.5 / (ls * ls);
    for &p in &PLAYERS {
        let t = targets_by_p[p];
        let z = standardized_target_z(spec, p, t);
        z_sum += z;
        let rbf_coord = if spec.target_rbf_in_z_space {
            z
        } else {
            f64::from(t)
        };
        for (k, &knot) in spec.target_rbf_knots.iter().enumerate() {
            let d = rbf_coord - knot;
            rbf_sums[k] += (-d * d * inv_2ls2).exp();
        }
    }
    let z_avg = z_sum / 5.0;
    let cap = base.static_ones.len()
        + usize::from(spec.use_cont_target)
        + rbf_sums.len()
        + base.active_slope_cols.len();
    let mut idx = Vec::with_capacity(cap);
    let mut val = Vec::with_capacity(cap);
    for &c in &base.static_ones {
        if c < base.z_col {
            idx.push(c);
            val.push(1.0);
        }
    }
    if spec.use_cont_target && z_avg.abs() > 1e-9 {
        idx.push(base.z_col);
        val.push(z_avg);
    }
    for (k, &rs) in rbf_sums.iter().enumerate() {
        let v = rs / 5.0;
        if v > 1e-9 {
            idx.push(base.rbf_start_col + (k as u16));
            val.push(v);
        }
    }
    for &c in &base.static_ones {
        if c >= base.z_col {
            idx.push(c);
            val.push(1.0);
        }
    }
    if z_avg.abs() > 1e-9 {
        for &c in &base.active_slope_cols {
            idx.push(c);
            val.push(z_avg);
        }
    }
    SparseRow { idx, val }
}


#[allow(clippy::too_many_arguments)]
pub fn build_feature_plan_spec(
    boards_s: &[String],
    turns_s: &[String],
    hazards_s: &[String],
    voids_s: &[String],
    hmoves_s: &[String],
    lucks_s: &[String],
    sks_s: &[String],
    cmds_s: &[String],
    decks_s: &[String],
    ms_s: &[String],
    pu_s: &[String],
    fh_s: &[String],
    gs_s: &[String],
    slots_s: &[String],
    target_range: TargetRangeConfig,
) -> FeaturePlanSpec {
    let use_cont_target = target_range.max > target_range.min;
    // Center shared target RBF knots in standardized `z_p` space so 2P (T~31) and 6P (T~19)
    // share aligned curvature peaks instead of blurring raw-T peaks across player counts!
    let target_rbf_knots: Vec<f64> = if use_cont_target {
        vec![-2.0, -1.0, 0.0, 1.0, 2.0]
    } else {
        Vec::new()
    };
    let target_rbf_length_scale = 1.15;
    let target_rbf_in_z_space = use_cont_target;

    let main_end = 1
        + boards_s.len()
        + turns_s.len()
        + hazards_s.len()
        + voids_s.len()
        + hmoves_s.len()
        + lucks_s.len()
        + sks_s.len()
        + cmds_s.len()
        + decks_s.len()
        + ms_s.len()
        + pu_s.len()
        + fh_s.len()
        + gs_s.len()
        + usize::from(use_cont_target)
        + target_rbf_knots.len();

    let mut target_slope_interactions: Vec<TargetSlopeInteractionSpec> = Vec::new();
    if use_cont_target {
        for v in boards_s {
            target_slope_interactions.push(TargetSlopeInteractionSpec {
                axis: "board".to_owned(),
                val: v.clone(),
            });
        }
        for v in turns_s {
            target_slope_interactions.push(TargetSlopeInteractionSpec {
                axis: "turn_order".to_owned(),
                val: v.clone(),
            });
        }
        for v in ms_s {
            target_slope_interactions.push(TargetSlopeInteractionSpec {
                axis: "move_steps".to_owned(),
                val: v.clone(),
            });
        }
        for v in hazards_s.iter().take(4) {
            target_slope_interactions.push(TargetSlopeInteractionSpec {
                axis: "hazards".to_owned(),
                val: v.clone(),
            });
        }
        for v in hmoves_s {
            target_slope_interactions.push(TargetSlopeInteractionSpec {
                axis: "hazard_move".to_owned(),
                val: v.clone(),
            });
        }
        for v in lucks_s {
            target_slope_interactions.push(TargetSlopeInteractionSpec {
                axis: "luck".to_owned(),
                val: v.clone(),
            });
        }
        for v in decks_s {
            target_slope_interactions.push(TargetSlopeInteractionSpec {
                axis: "deck_exhaustion".to_owned(),
                val: v.clone(),
            });
        }
    }

    let mut group_a: Vec<(&str, &str)> = Vec::new();
    for v in voids_s {
        group_a.push(("void_rule", v.as_str()));
    }
    for v in hmoves_s {
        group_a.push(("hazard_move", v.as_str()));
    }
    for v in turns_s {
        group_a.push(("turn_order", v.as_str()));
    }
    for v in ms_s {
        group_a.push(("move_steps", v.as_str()));
    }
    for v in hazards_s.iter().take(4) {
        group_a.push(("hazards", v.as_str()));
    }
    for v in boards_s {
        group_a.push(("board", v.as_str()));
    }

    let mut group_b: Vec<(&str, &str)> = Vec::new();
    for v in lucks_s {
        group_b.push(("luck", v.as_str()));
    }
    for v in pu_s {
        group_b.push(("power_use", v.as_str()));
    }
    for v in fh_s {
        group_b.push(("fresh_hex", v.as_str()));
    }
    for v in gs_s {
        group_b.push(("goal_swap", v.as_str()));
    }
    for v in slots_s {
        group_b.push(("sanctuary_slot", v.as_str()));
    }
    for v in cmds_s.iter().take(3) {
        group_b.push(("command", v.as_str()));
    }
    for v in hmoves_s {
        group_b.push(("hazard_move", v.as_str()));
    }

    // Cap total dim <= 180 (TS uses Uint16Array; keeps 180x180 Cholesky fast while covering key
    // physical `group_a x group_a` interactions like `turn_order x hazards` and `hazards x void_rule`!).
    let max_inter = 180usize.saturating_sub(main_end + target_slope_interactions.len());
    let mut interactions = Vec::with_capacity(max_inter);
    let mut seen_inter: HashSet<(&'static str, String, &'static str, String)> = HashSet::new();
    let mut push_inter = |aa: &'static str, av: &str, ba: &'static str, bv: &str| {
        if interactions.len() >= max_inter || aa == ba {
            return;
        }
        let key = if aa <= ba {
            (aa, av.to_owned(), ba, bv.to_owned())
        } else {
            (ba, bv.to_owned(), aa, av.to_owned())
        };
        if seen_inter.insert(key) {
            interactions.push(FeatureInteractionSpec {
                a_axis: aa.to_owned(),
                a_val: av.to_owned(),
                b_axis: ba.to_owned(),
                b_val: bv.to_owned(),
            });
        }
    };
    // Priority 1: Core physical pacing/friction interactions within `group_a`
    for b in boards_s {
        for ms in ms_s {
            push_inter("board", b, "move_steps", ms);
        }
        for tr in turns_s {
            push_inter("board", b, "turn_order", tr);
        }
    }
    for tr in turns_s {
        for hz in hazards_s.iter().take(6) {
            push_inter("turn_order", tr, "hazards", hz);
        }
        for hm in hmoves_s {
            push_inter("turn_order", tr, "hazard_move", hm);
        }
        for vr in voids_s {
            push_inter("turn_order", tr, "void_rule", vr);
        }
    }
    for hz in hazards_s.iter().take(6) {
        for vr in voids_s {
            push_inter("hazards", hz, "void_rule", vr);
        }
        for hm in hmoves_s {
            push_inter("hazards", hz, "hazard_move", hm);
        }
    }
    // Priority 2: Cross-group interactions (including all active commands such as `hijack3`)
    for &(aa, av) in &group_a {
        for &(ba, bv) in &group_b {
            push_inter(aa, av, ba, bv);
        }
        for cmd in cmds_s.iter().skip(3) {
            push_inter(aa, av, "command", cmd);
        }
    }

    FeaturePlanSpec {
        version: 2,
        dim: main_end + interactions.len() + target_slope_interactions.len(),
        main_end,
        boards: boards_s.to_vec(),
        turns: turns_s.to_vec(),
        hazards: hazards_s.to_vec(),
        voids: voids_s.to_vec(),
        hmoves: hmoves_s.to_vec(),
        lucks: lucks_s.to_vec(),
        sks: sks_s.to_vec(),
        cmds: cmds_s.to_vec(),
        decks: decks_s.to_vec(),
        ladders: Vec::new(),
        move_steps: ms_s.to_vec(),
        power_uses: pu_s.to_vec(),
        fresh_hexes: fh_s.to_vec(),
        goal_swaps: gs_s.to_vec(),
        use_cont_target,
        cont_target_center: 18.6,
        cont_target_scale: 5.0,
        target_min: target_range.min,
        target_max: target_range.max,
        target_rbf_knots,
        target_rbf_length_scale,
        target_rbf_in_z_space,
        interactions,
        target_slope_interactions,
    }
}

impl FeaturePlanSpec {
    /// Exposes this self-describing feature plan's active categorical domains keyed by canonical
    /// `lablife_core::AxisId` so downstream tools never duplicate axis-name strings.
    #[must_use]
    pub fn axis_domains_map(&self) -> BTreeMap<AxisId, Vec<String>> {
        let mut out = BTreeMap::new();
        out.insert(AxisId::Board, self.boards.clone());
        out.insert(AxisId::TurnOrder, self.turns.clone());
        out.insert(AxisId::Hazards, self.hazards.clone());
        out.insert(AxisId::VoidRule, self.voids.clone());
        out.insert(AxisId::HazardMove, self.hmoves.clone());
        out.insert(AxisId::Luck, self.lucks.clone());
        out.insert(AxisId::Command, self.cmds.clone());
        out.insert(AxisId::DeckExhaustion, self.decks.clone());
        out.insert(AxisId::PowerUse, self.power_uses.clone());
        out.insert(AxisId::FreshHex, self.fresh_hexes.clone());
        out.insert(AxisId::GoalSwap, self.goal_swaps.clone());
        out
    }
}
