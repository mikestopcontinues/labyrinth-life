use super::keys::{
    effective_chapters_mode, effective_creativity_mode, effective_deck_exhaustion,
    effective_faith_mode, effective_fresh_hex, effective_goal_swap, effective_greed_reinvention,
    effective_know_how, effective_last_lap_finale, effective_market_mode,
    effective_mid_stride_play, effective_move_steps, effective_power_use,
    effective_side_hustle_mode, effective_two_player_mode, read_axis_for_interaction,
};
use super::types::{
    FeatureInteractionSpec, FeaturePlanDomains, FeaturePlanSpec, PRIMARY_PLAYERS, SparseRow,
    TargetRangeConfig, TargetSlopeInteractionSpec,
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
    let mut static_ones = Vec::with_capacity(28);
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
    let mkt_key = effective_market_mode(&ax.market_mode);
    let ch_key = effective_chapters_mode(&ax.chapters_mode);
    let sh_key = effective_side_hustle_mode(&ax.side_hustle_mode);
    let gr_key = effective_greed_reinvention(&ax.greed_reinvention);
    let ll_key = effective_last_lap_finale(&ax.last_lap_finale);
    let mid_key = effective_mid_stride_play(&ax.mid_stride_play);
    let cr_key = effective_creativity_mode(mkt_key, &ax.creativity_mode);
    let fa_key = effective_faith_mode(&ax.faith_mode);
    let tp_key = effective_two_player_mode(&ax.two_player_mode);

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
    push_one_hot(&spec.market_modes, mkt_key);
    push_one_hot(&spec.chapters_modes, ch_key);
    push_one_hot(&spec.side_hustle_modes, sh_key);
    push_one_hot(&spec.greed_reinventions, gr_key);
    push_one_hot(&spec.last_lap_finales, ll_key);
    push_one_hot(&spec.mid_stride_plays, mid_key);
    push_one_hot(&spec.creativity_modes, cr_key);
    push_one_hot(&spec.faith_modes, fa_key);
    push_one_hot(&spec.two_player_modes, tp_key);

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

    let mut active_slope_cols = Vec::with_capacity(8);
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

/// Evaluates 4-player-count (`2P..=5P`) averaged `FeaturePlanSpec` v2 features for a ruleset
/// at `targets_by_p` (used for `players = 0` Audience ridge surrogates and config-level D-optimal leverage).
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
        + d.turns.len()
        + d.hazards.len()
        + d.voids.len()
        + d.hmoves.len()
        + d.lucks.len()
        + d.sks.len()
        + d.cmds.len()
        + d.decks.len()
        + d.move_steps.len()
        + d.power_uses.len()
        + d.fresh_hexes.len()
        + d.goal_swaps.len()
        + d.market_modes.len()
        + d.chapters_modes.len()
        + d.side_hustle_modes.len()
        + d.greed_reinventions.len()
        + d.last_lap_finales.len()
        + d.mid_stride_plays.len()
        + d.creativity_modes.len()
        + d.faith_modes.len()
        + d.two_player_modes.len()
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
        push_slopes("turn_order", d.turns);
        push_slopes("move_steps", d.move_steps);
        push_slopes("hazards", &d.hazards[..d.hazards.len().min(4)]);
        push_slopes("hazard_move", d.hmoves);
        push_slopes("luck", d.lucks);
        push_slopes("deck_exhaustion", d.decks);
        push_slopes("chapters_mode", d.chapters_modes);
        push_slopes("mid_stride_play", d.mid_stride_plays);
        push_slopes("side_hustle_mode", d.side_hustle_modes);
        push_slopes("market_mode", d.market_modes);
        push_slopes("last_lap_finale", d.last_lap_finales);
        push_slopes("two_player_mode", d.two_player_modes);
    }

    // Cap total dim <= 300 (fits u16 indices cleanly; keeps 300x300 Cholesky sub-millisecond
    // while giving full coverage for Wave-A/B Priority-0 + physical interactions).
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

    // Priority 0: Wave-A/B structural synergy pairs
    for mkt in d.market_modes {
        for ch in d.chapters_modes {
            push_inter("market_mode", mkt, "chapters_mode", ch);
        }
        for cr in d.creativity_modes {
            push_inter("market_mode", mkt, "creativity_mode", cr);
        }
        for gs in d.goal_swaps {
            push_inter("market_mode", mkt, "goal_swap", gs);
        }
    }
    for mid in d.mid_stride_plays {
        for hm in d.hmoves {
            push_inter("mid_stride_play", mid, "hazard_move", hm);
        }
        for tr in d.turns {
            push_inter("mid_stride_play", mid, "turn_order", tr);
        }
    }
    for sl in d.slots {
        for sh in d.side_hustle_modes {
            push_inter("sanctuary_slot", sl, "side_hustle_mode", sh);
        }
    }
    for ch in d.chapters_modes {
        for gs in d.goal_swaps {
            push_inter("chapters_mode", ch, "goal_swap", gs);
        }
        for ll in d.last_lap_finales {
            push_inter("chapters_mode", ch, "last_lap_finale", ll);
        }
        for gr in d.greed_reinventions {
            push_inter("chapters_mode", ch, "greed_reinvention", gr);
        }
    }
    for tp in d.two_player_modes {
        for b in d.boards {
            push_inter("two_player_mode", tp, "board", b);
        }
        for mkt in d.market_modes {
            push_inter("two_player_mode", tp, "market_mode", mkt);
        }
    }

    // Priority 1: Core physical pacing/friction interactions
    for b in d.boards {
        for ms in d.move_steps {
            push_inter("board", b, "move_steps", ms);
        }
        for tr in d.turns {
            push_inter("board", b, "turn_order", tr);
        }
    }
    for tr in d.turns {
        for hz in d.hazards.iter().take(6) {
            push_inter("turn_order", tr, "hazards", hz);
        }
        for hm in d.hmoves {
            push_inter("turn_order", tr, "hazard_move", hm);
        }
        for vr in d.voids {
            push_inter("turn_order", tr, "void_rule", vr);
        }
    }
    for hz in d.hazards.iter().take(6) {
        for vr in d.voids {
            push_inter("hazards", hz, "void_rule", vr);
        }
        for hm in d.hmoves {
            push_inter("hazards", hz, "hazard_move", hm);
        }
    }

    // Priority 2: Cross-group interactions
    let mut group_a: Vec<(&'static str, &str)> = Vec::new();
    for v in d.voids {
        group_a.push(("void_rule", v.as_str()));
    }
    for v in d.hmoves {
        group_a.push(("hazard_move", v.as_str()));
    }
    for v in d.turns {
        group_a.push(("turn_order", v.as_str()));
    }
    for v in d.hazards.iter().take(4) {
        group_a.push(("hazards", v.as_str()));
    }
    for v in d.boards {
        group_a.push(("board", v.as_str()));
    }
    for v in d.market_modes {
        group_a.push(("market_mode", v.as_str()));
    }
    for v in d.chapters_modes {
        group_a.push(("chapters_mode", v.as_str()));
    }

    let mut group_b: Vec<(&'static str, &str)> = Vec::new();
    for v in d.lucks {
        group_b.push(("luck", v.as_str()));
    }
    for v in d.power_uses {
        group_b.push(("power_use", v.as_str()));
    }
    for v in d.fresh_hexes {
        group_b.push(("fresh_hex", v.as_str()));
    }
    for v in d.goal_swaps {
        group_b.push(("goal_swap", v.as_str()));
    }
    for v in d.slots {
        group_b.push(("sanctuary_slot", v.as_str()));
    }
    for v in d.cmds {
        group_b.push(("command", v.as_str()));
    }
    for v in d.side_hustle_modes {
        group_b.push(("side_hustle_mode", v.as_str()));
    }
    for v in d.mid_stride_plays {
        group_b.push(("mid_stride_play", v.as_str()));
    }
    for v in d.last_lap_finales {
        group_b.push(("last_lap_finale", v.as_str()));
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
        turns: d.turns.to_vec(),
        hazards: d.hazards.to_vec(),
        voids: d.voids.to_vec(),
        hmoves: d.hmoves.to_vec(),
        lucks: d.lucks.to_vec(),
        sks: d.sks.to_vec(),
        cmds: d.cmds.to_vec(),
        decks: d.decks.to_vec(),
        ladders: Vec::new(),
        move_steps: d.move_steps.to_vec(),
        power_uses: d.power_uses.to_vec(),
        fresh_hexes: d.fresh_hexes.to_vec(),
        goal_swaps: d.goal_swaps.to_vec(),
        market_modes: d.market_modes.to_vec(),
        chapters_modes: d.chapters_modes.to_vec(),
        side_hustle_modes: d.side_hustle_modes.to_vec(),
        greed_reinventions: d.greed_reinventions.to_vec(),
        last_lap_finales: d.last_lap_finales.to_vec(),
        mid_stride_plays: d.mid_stride_plays.to_vec(),
        creativity_modes: d.creativity_modes.to_vec(),
        faith_modes: d.faith_modes.to_vec(),
        two_player_modes: d.two_player_modes.to_vec(),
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
        out.insert(AxisId::Market, self.market_modes.clone());
        out.insert(AxisId::Chapters, self.chapters_modes.clone());
        out.insert(AxisId::SideHustle, self.side_hustle_modes.clone());
        out.insert(AxisId::GreedReinvention, self.greed_reinventions.clone());
        out.insert(AxisId::LastLap, self.last_lap_finales.clone());
        out.insert(AxisId::MidStride, self.mid_stride_plays.clone());
        out.insert(AxisId::Creativity, self.creativity_modes.clone());
        out.insert(AxisId::Faith, self.faith_modes.clone());
        out.insert(AxisId::TwoPlayerMode, self.two_player_modes.clone());
        out
    }
}
