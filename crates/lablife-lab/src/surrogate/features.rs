use super::keys::NormalizedAxes;
use super::types::{
    FeatureInteractionSpec, FeaturePlanDomains, FeaturePlanSpec, PRIMARY_PLAYERS, SparseRow,
    TargetRangeConfig, TargetSlopeInteractionSpec,
};
use lablife_audience::RulesetAxes;
use lablife_core::AxisId;
use std::collections::{BTreeMap, HashSet};

/// Canonical per-player-count center targets `[0, 0, 24, 20, 18, 16, 15]` for cell-specific `z_p`.
pub const CANON_TARGET_BY_P: [f64; 7] = [0.0, 0.0, 24.0, 20.0, 18.0, 16.0, 15.0];

/// Precomputed target-independent rule features for a ruleset `ax`, enabling fast target curve
/// evaluation across `target_min..=target_max` with zero redundant string matching.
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
    let mut static_ones = Vec::with_capacity(24);
    static_ones.push(0u16);
    let mut col = 1usize;

    let mut push_one_hot = |list: &[String], actual: &str| {
        if let Some(pos) = list.iter().position(|s| s == actual) {
            static_ones.push((col + pos) as u16);
        }
        col += list.len();
    };

    let n = NormalizedAxes::from_axes(ax);
    let sk_key = n.sk_key();

    push_one_hot(&spec.boards, n.board);
    push_one_hot(&spec.hmoves, n.hazard_move);
    push_one_hot(&spec.fresh_hexes, n.fresh_hex);
    push_one_hot(&spec.goal_swaps, n.goal_swap);
    push_one_hot(&spec.lucks, n.luck);
    push_one_hot(&spec.philosophies, n.philosophy_mode);
    push_one_hot(&spec.sks, &sk_key);
    push_one_hot(&spec.cmds, n.command);
    push_one_hot(&spec.stealth_modes, n.stealth_mode);
    push_one_hot(&spec.charm_modes, n.charm_mode);
    push_one_hot(&spec.chapters_modes, n.chapters_mode);
    push_one_hot(&spec.side_hustle_modes, n.side_hustle_mode);
    push_one_hot(&spec.greed_reinventions, n.greed_reinvention);

    let z_col = col as u16;
    if spec.use_cont_target {
        col += 1;
    }
    let rbf_start_col = col as u16;
    col += spec.target_rbf_knots.len();
    debug_assert_eq!(col, spec.main_end);

    for (i, it) in spec.interactions.iter().enumerate() {
        if n.axis_value(&it.a_axis) == it.a_val && n.axis_value(&it.b_axis) == it.b_val {
            static_ones.push((col + i) as u16);
        }
    }
    col += spec.interactions.len();

    let mut active_slope_cols = Vec::with_capacity(8);
    for (i, it) in spec.target_slope_interactions.iter().enumerate() {
        if n.axis_value(&it.axis) == it.val {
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

/// Evaluates `FeaturePlanSpec` v2 features for ANY cell `(ax, players, target_p)`.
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

/// Evaluates 4-player-count (`2P..=5P`) averaged `FeaturePlanSpec` v2 features for a ruleset.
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
    let denom = PRIMARY_PLAYERS.len() as f64;
    for &p in &PRIMARY_PLAYERS {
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
    let z_avg = z_sum / denom;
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
        let v = rs / denom;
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

#[must_use]
pub fn build_feature_plan_spec(
    d: &FeaturePlanDomains<'_>,
    target_range: TargetRangeConfig,
) -> FeaturePlanSpec {
    let use_cont_target = target_range.max > target_range.min;
    let target_rbf_knots: Vec<f64> = if use_cont_target {
        vec![-2.0, -1.0, 0.0, 1.0, 2.0]
    } else {
        Vec::new()
    };
    let target_rbf_length_scale = 1.15;
    let target_rbf_in_z_space = use_cont_target;

    let main_end = 1
        + d.boards.len()
        + d.hmoves.len()
        + d.fresh_hexes.len()
        + d.goal_swaps.len()
        + d.lucks.len()
        + d.philosophies.len()
        + d.sks.len()
        + d.cmds.len()
        + d.stealth_modes.len()
        + d.charm_modes.len()
        + d.chapters_modes.len()
        + d.side_hustle_modes.len()
        + d.greed_reinventions.len()
        + usize::from(use_cont_target)
        + target_rbf_knots.len();

    let mut target_slope_interactions: Vec<TargetSlopeInteractionSpec> = Vec::new();
    if use_cont_target {
        let mut push_slopes = |axis: &str, vals: &[String]| {
            for v in vals {
                target_slope_interactions.push(TargetSlopeInteractionSpec {
                    axis: axis.to_owned(),
                    val: v.clone(),
                });
            }
        };
        push_slopes("board", d.boards);
        push_slopes("hazard_move", d.hmoves);
        push_slopes("fresh_hex", d.fresh_hexes);
        push_slopes("luck", d.lucks);
        push_slopes("philosophy_mode", d.philosophies);
        push_slopes("command", d.cmds);
        push_slopes("stealth_mode", d.stealth_modes);
        push_slopes("charm_mode", d.charm_modes);
        push_slopes("chapters_mode", d.chapters_modes);
        push_slopes("side_hustle_mode", d.side_hustle_modes);
        push_slopes("greed_reinvention", d.greed_reinventions);
    }

    // Cap total dim <= 300 (fits u16 indices cleanly; keeps Cholesky sub-millisecond).
    let max_inter = 300usize.saturating_sub(main_end + target_slope_interactions.len());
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

    // Priority 0: Core structural synergy pairs across the 14 v13 axes.
    for b in d.boards {
        for hm in d.hmoves {
            push_inter("board", b, "hazard_move", hm);
        }
        for st in d.stealth_modes {
            push_inter("board", b, "stealth_mode", st);
        }
        for fh in d.fresh_hexes {
            push_inter("board", b, "fresh_hex", fh);
        }
    }
    for sl in d.slots {
        for sh in d.side_hustle_modes {
            push_inter("sanctuary_slot", sl, "side_hustle_mode", sh);
        }
        for cmd in d.cmds {
            push_inter("sanctuary_slot", sl, "command", cmd);
        }
        for ca in d.charm_modes {
            push_inter("sanctuary_slot", sl, "charm_mode", ca);
        }
    }
    for ch in d.chapters_modes {
        for gs in d.goal_swaps {
            push_inter("chapters_mode", ch, "goal_swap", gs);
        }
        for ph in d.philosophies {
            push_inter("chapters_mode", ch, "philosophy_mode", ph);
        }
        for gr in d.greed_reinventions {
            push_inter("chapters_mode", ch, "greed_reinvention", gr);
        }
    }
    for ph in d.philosophies {
        for gs in d.goal_swaps {
            push_inter("philosophy_mode", ph, "goal_swap", gs);
        }
        for gr in d.greed_reinventions {
            push_inter("philosophy_mode", ph, "greed_reinvention", gr);
        }
    }
    for cmd in d.cmds {
        for ca in d.charm_modes {
            push_inter("command", cmd, "charm_mode", ca);
        }
        for hm in d.hmoves {
            push_inter("command", cmd, "hazard_move", hm);
        }
    }

    // Priority 1: Remaining cross-axis pairs up to dim cap.
    let mut group_a: Vec<(&'static str, &str)> = Vec::new();
    for v in d.hmoves {
        group_a.push(("hazard_move", v.as_str()));
    }
    for v in d.boards {
        group_a.push(("board", v.as_str()));
    }
    for v in d.chapters_modes {
        group_a.push(("chapters_mode", v.as_str()));
    }
    for v in d.slots {
        group_a.push(("sanctuary_slot", v.as_str()));
    }
    for v in d.cmds {
        group_a.push(("command", v.as_str()));
    }

    let mut group_b: Vec<(&'static str, &str)> = Vec::new();
    for v in d.lucks {
        group_b.push(("luck", v.as_str()));
    }
    for v in d.philosophies {
        group_b.push(("philosophy_mode", v.as_str()));
    }
    for v in d.fresh_hexes {
        group_b.push(("fresh_hex", v.as_str()));
    }
    for v in d.goal_swaps {
        group_b.push(("goal_swap", v.as_str()));
    }
    for v in d.stealth_modes {
        group_b.push(("stealth_mode", v.as_str()));
    }
    for v in d.charm_modes {
        group_b.push(("charm_mode", v.as_str()));
    }
    for v in d.side_hustle_modes {
        group_b.push(("side_hustle_mode", v.as_str()));
    }
    for v in d.greed_reinventions {
        group_b.push(("greed_reinvention", v.as_str()));
    }

    for &(aa, av) in &group_a {
        for &(ba, bv) in &group_b {
            push_inter(aa, av, ba, bv);
        }
    }

    FeaturePlanSpec {
        version: 2,
        dim: main_end + interactions.len() + target_slope_interactions.len(),
        main_end,
        boards: d.boards.to_vec(),
        hmoves: d.hmoves.to_vec(),
        fresh_hexes: d.fresh_hexes.to_vec(),
        goal_swaps: d.goal_swaps.to_vec(),
        lucks: d.lucks.to_vec(),
        philosophies: d.philosophies.to_vec(),
        sks: d.sks.to_vec(),
        cmds: d.cmds.to_vec(),
        stealth_modes: d.stealth_modes.to_vec(),
        charm_modes: d.charm_modes.to_vec(),
        chapters_modes: d.chapters_modes.to_vec(),
        side_hustle_modes: d.side_hustle_modes.to_vec(),
        greed_reinventions: d.greed_reinventions.to_vec(),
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
        out.insert(AxisId::HazardMove, self.hmoves.clone());
        out.insert(AxisId::FreshHex, self.fresh_hexes.clone());
        out.insert(AxisId::GoalSwap, self.goal_swaps.clone());
        out.insert(AxisId::Luck, self.lucks.clone());
        out.insert(AxisId::Philosophy, self.philosophies.clone());
        out.insert(AxisId::Command, self.cmds.clone());
        out.insert(AxisId::Stealth, self.stealth_modes.clone());
        out.insert(AxisId::Charm, self.charm_modes.clone());
        out.insert(AxisId::Chapters, self.chapters_modes.clone());
        out.insert(AxisId::SideHustle, self.side_hustle_modes.clone());
        out.insert(AxisId::GreedReinvention, self.greed_reinventions.clone());
        out
    }
}
