//! Pure zero-I/O Bayesian surrogate, uncapped mixed-radix Cartesian space,
//! CSR sparse weighted ridge regression, and tempered two-part weighted-random
//! batch acquisition core.

use crate::v7_lab::{V7Axes, V7LabRow, build_ruleset_from_axes, count_rules_weight};
use labyrinth_rules::types::{RulesetConfig, TurnOrderMode};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const EXACT_ENUM_THRESHOLD: usize = 10_000;
pub const MAX_PERSISTED_SURROGATES: usize = 2_500;
pub const CARRY_OVER_PER_BOARD: usize = 400;
pub const NEIGHBOR_LEADERS_PER_BOARD: usize = 24;
pub const NEIGHBOR_CAP_PER_BOARD: usize = 300;
pub const PROBE_TOTAL_BUDGET: usize = 2_000;
pub const TOP_K_KITS: usize = 4;
pub const PLAYERS: [usize; 5] = [2, 3, 4, 5, 6];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoardId {
    Open,
    Pm18,
    Pm9,
}

impl BoardId {
    pub const ALL: [Self; 3] = [Self::Open, Self::Pm18, Self::Pm9];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Pm18 => "pm18",
            Self::Pm9 => "pm9",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Pm18 => "PM18",
            Self::Pm9 => "PM9",
        }
    }

    #[must_use]
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "pm18" => Some(Self::Pm18),
            "pm9" => Some(Self::Pm9),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetRangeConfig {
    #[serde(default = "default_target_min")]
    pub min: i16,
    #[serde(default = "default_target_max")]
    pub max: i16,
    #[serde(default = "default_target_coarse_step")]
    pub coarse_step: i16,
}

const fn default_target_min() -> i16 {
    10
}
const fn default_target_max() -> i16 {
    30
}
const fn default_target_coarse_step() -> i16 {
    3
}

impl Default for TargetRangeConfig {
    fn default() -> Self {
        Self {
            min: default_target_min(),
            max: default_target_max(),
            coarse_step: default_target_coarse_step(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetLadderOption {
    pub id: String,
    pub label: String,
    pub mode: String, // "fixed" | "auto"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub targets: Option<HashMap<String, i16>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_offset: Option<i16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SweepAxesConfig {
    pub board: Vec<String>,
    pub turn_order: Vec<String>,
    pub hazards: Vec<String>,
    pub void_rule: Vec<String>,
    pub hazard_move: Vec<String>,
    pub luck: Vec<String>,
    pub sanctuary_slot: Vec<String>,
    pub sanctuary_mode: Vec<String>,
    pub know_how_override: Vec<String>,
    pub command: Vec<String>,
    pub deck_exhaustion: Vec<String>,
    #[serde(default)]
    pub target_ladders: Vec<String>,
    #[serde(default)]
    pub move_steps: Vec<String>,
    #[serde(default)]
    pub power_use: Vec<String>,
    #[serde(default)]
    pub fresh_hex: Vec<String>,
    #[serde(default)]
    pub goal_swap: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepConstraints {
    pub require_coherent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepSamplerConfig {
    pub max_cell_n: usize,
    pub frontier_alpha: f64,
    pub open_weight: f64,
    pub batch_games: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepConfig {
    pub schema_version: u32,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<String>,
    pub axes: SweepAxesConfig,
    #[serde(default)]
    pub target_ladders: Vec<TargetLadderOption>,
    #[serde(default)]
    pub target_range: TargetRangeConfig,
    pub constraints: SweepConstraints,
    pub sampler: SweepSamplerConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureInteractionSpec {
    pub a_axis: String,
    pub a_val: String,
    pub b_axis: String,
    pub b_val: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetSlopeInteractionSpec {
    pub axis: String,
    pub val: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeaturePlanSpec {
    pub version: u32,
    pub dim: usize,
    pub main_end: usize,
    pub boards: Vec<String>,
    pub turns: Vec<String>,
    pub hazards: Vec<String>,
    pub voids: Vec<String>,
    pub hmoves: Vec<String>,
    pub lucks: Vec<String>,
    pub sks: Vec<String>,
    pub cmds: Vec<String>,
    pub decks: Vec<String>,
    pub ladders: Vec<String>,
    #[serde(default)]
    pub move_steps: Vec<String>,
    #[serde(default)]
    pub power_uses: Vec<String>,
    #[serde(default)]
    pub fresh_hexes: Vec<String>,
    #[serde(default)]
    pub goal_swaps: Vec<String>,
    pub use_cont_target: bool,
    pub cont_target_center: f64,
    pub cont_target_scale: f64,
    pub target_min: i16,
    pub target_max: i16,
    pub target_rbf_knots: Vec<f64>,
    pub target_rbf_length_scale: f64,
    #[serde(default)]
    pub target_rbf_in_z_space: bool,
    pub interactions: Vec<FeatureInteractionSpec>,
    pub target_slope_interactions: Vec<TargetSlopeInteractionSpec>,
}

#[derive(Debug, Clone)]
pub struct SparseRow {
    pub idx: Vec<u16>,
    pub val: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct CsrMatrix {
    pub n_rows: usize,
    pub dim: usize,
    pub offsets: Vec<usize>,
    pub idx_buf: Vec<u16>,
    pub val_buf: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct RidgeFit {
    pub beta: Vec<f64>,
    pub cov_beta: Vec<f64>,
    pub tau2: f64,
    pub dim: usize,
    pub n_obs: usize,
}

#[derive(Debug, Clone)]
pub struct SkCombo {
    pub slot: String,
    pub mode: String,
    pub kh_ov: String,
    pub slug: String,
    pub sk_key: String,
}

#[derive(Debug, Clone)]
pub struct HazardVoidPair {
    pub hazards: String,
    pub void_rule: String,
    pub goal_swap: String,
    pub coherent: bool,
}

#[derive(Debug, Clone)]
pub struct GridConfig {
    pub idx: usize,
    pub id: String,
    pub key: String,
    pub label: String,
    pub board: BoardId,
    pub ladder_id: String,
    pub target_seg: String,
    pub targets_by_p: [i16; 7],
    pub coherent: bool,
    pub axes: V7Axes,
    pub ruleset: RulesetConfig,
    pub sparse: SparseRow,
}

#[must_use]
pub fn effective_know_how(slot: &str, kh_ov: &str) -> &'static str {
    if slot == "know-how" {
        ""
    } else if slot == "deviance" {
        if kh_ov == "remove-only" {
            "remove-only"
        } else {
            "remove-and-draw"
        }
    } else if kh_ov == "remove-and-draw" {
        "remove-and-draw"
    } else {
        "remove-only"
    }
}

#[must_use]
pub fn effective_deck_exhaustion(deck: &str) -> &'static str {
    if deck == "no-reshuffle-sd" {
        "no-reshuffle-sd"
    } else {
        "reshuffle"
    }
}

#[must_use]
pub fn effective_move_steps(_ms: &str) -> &'static str {
    "5"
}

#[must_use]
pub fn effective_power_use(pu: &str) -> &'static str {
    if pu == "optional" {
        "optional"
    } else {
        "mandatory"
    }
}

#[must_use]
pub fn effective_fresh_hex(fh: &str) -> &'static str {
    match fh {
        "once-per-turn" => "once-per-turn",
        "exclude-turn-start" => "exclude-turn-start",
        _ => "off",
    }
}

#[must_use]
pub fn effective_goal_swap(void_rule: &str, gs: &str) -> &'static str {
    if void_rule != "optional-swap" {
        return "blind-top";
    }
    match gs {
        "draw2-pick1" => "draw2-pick1",
        "crossroads3" => "crossroads3",
        _ => "blind-top",
    }
}

#[must_use]
pub fn is_zero_void_hazard(hazards: &str) -> bool {
    matches!(hazards, "canonical" | "mismatch-only")
}

#[must_use]
pub fn semantic_cell_key(axes: &V7Axes, players: usize, target: i16) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        axes.board,
        axes.turn_order,
        axes.hazards,
        axes.void_rule,
        axes.hazard_move,
        axes.luck,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.command,
        effective_know_how(&axes.sanctuary_slot, &axes.know_how_override),
        effective_deck_exhaustion(&axes.deck_exhaustion),
        effective_move_steps(&axes.move_steps),
        effective_power_use(&axes.power_use),
        effective_fresh_hex(&axes.fresh_hex),
        effective_goal_swap(&axes.void_rule, &axes.goal_swap),
        players,
        target
    )
}

#[must_use]
pub fn resolve_auto_targets(turn_order: &str, hazards: &str, offset: i16) -> [i16; 7] {
    let to_enum = match turn_order {
        "move-first" => TurnOrderMode::MoveThenPlay,
        "play-then-move" => TurnOrderMode::PlayThenMove,
        _ => TurnOrderMode::ChoicePerTurn,
    };
    let (mp, de, vp) = match hazards {
        "physical-only" => (0, -1, -1),
        "mismatch-only" => (-1, 0, 0),
        "all-three" => (-1, -1, -1),
        _ => (-1, -1, 0),
    };
    let max_t = if offset > 0 { 20 } else { 18 };
    let mut out = [0i16; 7];
    for (p, slot) in out.iter_mut().enumerate().skip(2) {
        let vel_adj: i16 = match (turn_order, p) {
            ("move-first", 6) => 1,
            ("move-first", 5) => -1,
            ("move-first", _) => -2,
            ("choice", 6) => 3,
            ("choice", _) => 2,
            _ => 0,
        };
        let base_t =
            (crate::selfplay::v7_target_points(p, to_enum, mp, de, vp) + vel_adj).clamp(7, 18);
        *slot = (base_t + offset).clamp(7, max_t);
    }
    out
}

#[must_use]
pub fn resolve_targets(turn_order: &str, hazards: &str, ladder: &TargetLadderOption) -> [i16; 7] {
    if ladder.mode == "fixed"
        && let Some(map) = &ladder.targets
    {
        let mut out = [0i16; 7];
        for (p, def) in [(2, 24), (3, 20), (4, 18), (5, 16), (6, 15)] {
            let v = map.get(&p.to_string()).copied().unwrap_or(def);
            out[p] = v.clamp(7, 36);
        }
        return out;
    }
    resolve_auto_targets(turn_order, hazards, ladder.auto_offset.unwrap_or(0))
}

#[must_use]
pub fn target_segment_for(ladder: &TargetLadderOption) -> String {
    if ladder.mode == "fixed" {
        format!("0-to-{}", ladder.id)
    } else {
        ladder.auto_offset.unwrap_or(0).to_string()
    }
}

#[must_use]
pub fn full_key(ax: &V7Axes, target_seg: &str) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        ax.board,
        ax.turn_order,
        ax.hazards,
        ax.void_rule,
        ax.hazard_move,
        ax.luck,
        ax.sanctuary_slot,
        ax.sanctuary_mode,
        ax.command,
        ax.know_how_override,
        ax.deck_exhaustion,
        effective_move_steps(&ax.move_steps),
        effective_power_use(&ax.power_use),
        effective_fresh_hex(&ax.fresh_hex),
        effective_goal_swap(&ax.void_rule, &ax.goal_swap),
        target_seg
    )
}

fn read_axis_for_interaction<'a>(ax: &'a V7Axes, axis: &str) -> &'a str {
    match axis {
        "board" => &ax.board,
        "turn_order" => &ax.turn_order,
        "hazards" => &ax.hazards,
        "void_rule" => &ax.void_rule,
        "hazard_move" => &ax.hazard_move,
        "luck" => &ax.luck,
        "sanctuary_slot" => &ax.sanctuary_slot,
        "sanctuary_mode" => &ax.sanctuary_mode,
        "know_how_override" => effective_know_how(&ax.sanctuary_slot, &ax.know_how_override),
        "command" => &ax.command,
        "deck_exhaustion" => effective_deck_exhaustion(&ax.deck_exhaustion),
        "move_steps" => effective_move_steps(&ax.move_steps),
        "power_use" => effective_power_use(&ax.power_use),
        "fresh_hex" => effective_fresh_hex(&ax.fresh_hex),
        "goal_swap" => effective_goal_swap(&ax.void_rule, &ax.goal_swap),
        _ => "",
    }
}

#[must_use]
pub fn format_decoupled_label(ax: &V7Axes, board: BoardId, targets_by_p: &[i16; 7]) -> String {
    let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);
    let eff_ms = effective_move_steps(&ax.move_steps);
    let eff_pu = effective_power_use(&ax.power_use);
    let eff_fh = effective_fresh_hex(&ax.fresh_hex);
    let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
    let kh_part = if ax.know_how_override.is_empty() {
        String::new()
    } else {
        format!("({})", ax.know_how_override)
    };
    let deck_part = if eff_deck == "no-reshuffle-sd" {
        " · no-reshuffle"
    } else {
        ""
    };
    let steps_part = if eff_ms == "5" {
        String::new()
    } else {
        format!(" · {eff_ms}step")
    };
    let pu_part = if eff_pu == "optional" { " · opt-pwr" } else { "" };
    let fh_part = if eff_fh == "off" {
        String::new()
    } else {
        format!(" · fh:{eff_fh}")
    };
    let gs_part = if eff_gs == "blind-top" {
        String::new()
    } else {
        format!(" · gs:{eff_gs}")
    };
    format!(
        "{} · {} · {} · {} · {} · {} · {}:{}{kh_part} · {}{deck_part}{steps_part}{pu_part}{fh_part}{gs_part} · T*:{}/{}/{}/{}/{}",
        board.label(),
        ax.turn_order,
        ax.hazards,
        ax.void_rule,
        ax.hazard_move,
        ax.luck,
        ax.sanctuary_slot,
        ax.sanctuary_mode,
        ax.command,
        targets_by_p[2],
        targets_by_p[3],
        targets_by_p[4],
        targets_by_p[5],
        targets_by_p[6],
    )
}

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
pub fn precompute_rule_base(spec: &FeaturePlanSpec, ax: &V7Axes) -> RuleBaseFeatures {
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
    ax: &V7Axes,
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
    ax: &V7Axes,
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

/// Exact 5-step dynamic program finding the highest-scoring monotonic target schedule
/// in EITHER direction: non-increasing (`T_2 >= T_3 >= T_4 >= T_5 >= T_6`) OR
/// non-decreasing (`T_2 <= T_3 <= T_4 <= T_5 <= T_6`), returning whichever yields the higher
/// sum of per-player-count utilities (non-increasing wins exact ties).
#[must_use]
pub fn solve_monotonic_targets(curves: &[Vec<(i16, f64)>; 5]) -> [i16; 7] {
    if curves.iter().any(|c| c.is_empty() || c.len() != curves[0].len()) {
        return [0, 0, 24, 20, 18, 16, 15];
    }
    let n = curves[0].len();
    // Tiny deterministic tie-breaker toward `CANON_TARGET_BY_P` so flat/cold-start plateaus never slam
    // to extreme `[30, 30, 30, 30, 10]` boundaries while never overriding any real >1e-5 utility delta.
    let tie_score = |pi: usize, j: usize| -> f64 {
        let ref_t = CANON_TARGET_BY_P[PLAYERS[pi]];
        let dist = (f64::from(curves[pi][j].0) - ref_t).abs();
        curves[pi][j].1 - 1e-7 * dist
    };
    let solve_dir = |non_increasing: bool| -> ([i16; 7], f64) {
        let mut dp = vec![vec![f64::NEG_INFINITY; n]; 5];
        let mut parent = vec![vec![0usize; n]; 5];
        for (j, slot) in dp[0].iter_mut().enumerate().take(n) {
            *slot = tie_score(0, j);
        }
        for pi in 1..5 {
            if non_increasing {
                // `T[pi - 1] >= T[pi]`: suffix max over `prev_j >= j`
                let mut best_val = f64::NEG_INFINITY;
                let mut best_idx = n - 1;
                for j in (0..n).rev() {
                    if dp[pi - 1][j] > best_val {
                        best_val = dp[pi - 1][j];
                        best_idx = j;
                    }
                    dp[pi][j] = best_val + tie_score(pi, j);
                    parent[pi][j] = best_idx;
                }
            } else {
                // `T[pi - 1] <= T[pi]`: prefix max over `prev_j <= j`
                let mut best_val = f64::NEG_INFINITY;
                let mut best_idx = 0usize;
                for j in 0..n {
                    if dp[pi - 1][j] > best_val {
                        best_val = dp[pi - 1][j];
                        best_idx = j;
                    }
                    dp[pi][j] = best_val + tie_score(pi, j);
                    parent[pi][j] = best_idx;
                }
            }
        }
        let mut cur_j = 0usize;
        let mut best_final = f64::NEG_INFINITY;
        for (j, &v) in dp[4].iter().enumerate() {
            if v > best_final {
                best_final = v;
                cur_j = j;
            }
        }
        let mut out = [0i16; 7];
        let mut raw_sum = 0.0;
        for pi in (0..5).rev() {
            out[PLAYERS[pi]] = curves[pi][cur_j].0;
            raw_sum += curves[pi][cur_j].1;
            if pi > 0 {
                cur_j = parent[pi][cur_j];
            }
        }
        (out, raw_sum)
    };

    let (dec_sched, dec_score) = solve_dir(true);
    let (inc_sched, inc_score) = solve_dir(false);
    if inc_score > dec_score + 1e-9 {
        inc_sched
    } else {
        dec_sched
    }
}

/// Conditions a 1D `(R, p)` target curve `t in [t_min .. t_min + prior_means.len())` jointly on
/// `m` measured targets `obs: &[(i16, f64, f64)]` = `(target, obs_val, obs_var)` using a smooth
/// ruleset-plus-distance GP residual kernel:
///   `K(t, t') = tau2 * (0.75 + 0.25 * exp(-(t - t')^2 / (2 * 4.5^2)))`
///             `+ (if t == t' { epi(t) } else { 0.85 * sqrt(epi(t) * epi(t')) })`.
///
/// This eliminates Stage 2.5 "pothole evasion" (measuring `t = 18` below prior drags neighboring
/// `t = 19` down proportionally instead of leaving an optimistic unconditioned bump) and transfers
/// off-peak WAL measurements cleanly into both the curve and Stage 3's `5x5` Co-Kriging.
#[must_use]
pub fn condition_target_curve_1d(
    t_min: i16,
    prior_means: &[f64],
    prior_vars: &[f64],
    tau2: f64,
    obs: &[(i16, f64, f64)],
) -> (Vec<f64>, Vec<f64>) {
    let n_t = prior_means.len();
    if obs.is_empty() || n_t == 0 {
        return (prior_means.to_vec(), prior_vars.to_vec());
    }
    let tau2_eff = tau2.max(1e-8);
    let epi: Vec<f64> = prior_vars
        .iter()
        .map(|&v| (v - tau2_eff).max(0.0))
        .collect();
    let inv_2ls2 = 0.5 / (4.5 * 4.5);
    let cov_fn = |a: usize, b: usize| -> f64 {
        let dt = (a as f64) - (b as f64);
        let rbf = (-dt * dt * inv_2ls2).exp();
        let k_res = tau2_eff * (0.75 + 0.25 * rbf);
        // Smooth strictly-SPD epistemic correlation (Schur product of PSD `rbf` & rank-1 `sqrt(epi)`)
        // avoiding any discontinuous 15% step pothole at `|dt| = 1`!
        let k_epi = (0.80 + 0.20 * rbf) * (epi[a] * epi[b]).sqrt();
        k_res + k_epi
    };

    // Filter observations inside `[t_min, t_min + n_t)` and merge any duplicate targets via
    // exact inverse-variance precision addition so `S` can never become singular from duplicate `t`.
    let mut merged: Vec<Option<(f64, f64)>> = vec![None; n_t];
    for &(t, y, v) in obs {
        if t >= t_min {
            let k = (t - t_min) as usize;
            if k < n_t && y.is_finite() && v.is_finite() && v > 0.0 {
                let prec = 1.0 / v.max(1e-8);
                match merged[k] {
                    Some((prec_sum, py_sum)) => merged[k] = Some((prec_sum + prec, py_sum + prec * y)),
                    None => merged[k] = Some((prec, prec * y)),
                }
            }
        }
    }
    let mut valid_obs: Vec<(usize, f64, f64)> = Vec::with_capacity(obs.len());
    for (k, entry) in merged.into_iter().enumerate() {
        if let Some((prec_sum, py_sum)) = entry {
            valid_obs.push((k, py_sum / prec_sum, 1.0 / prec_sum));
        }
    }
    let m = valid_obs.len();
    if m == 0 {
        return (prior_means.to_vec(), prior_vars.to_vec());
    }

    let mut s_mat = vec![0.0f64; m * m];
    let mut resid = vec![0.0f64; m];
    for i in 0..m {
        let (ki, yi, vi) = valid_obs[i];
        resid[i] = yi - prior_means[ki];
        for j in 0..m {
            let (kj, _, _) = valid_obs[j];
            let mut c = cov_fn(ki, kj);
            if i == j {
                c += vi.max(1e-8);
            }
            s_mat[i * m + j] = c;
        }
    }
    let s_inv = cholesky_invert(&s_mat, m);
    let mut alpha = vec![0.0f64; m];
    for (i, slot) in alpha.iter_mut().enumerate().take(m) {
        let mut sum = 0.0;
        let row = i * m;
        for j in 0..m {
            sum += s_inv[row + j] * resid[j];
        }
        *slot = sum;
    }

    let mut post_m = vec![0.0f64; n_t];
    let mut post_v = vec![0.0f64; n_t];
    let mut k_vec = vec![0.0f64; m];
    for t_idx in 0..n_t {
        for i in 0..m {
            k_vec[i] = cov_fn(t_idx, valid_obs[i].0);
        }
        let mut dm = 0.0;
        let mut red = 0.0;
        for i in 0..m {
            dm += k_vec[i] * alpha[i];
            let row = i * m;
            let mut s_ik = 0.0;
            for j in 0..m {
                s_ik += s_inv[row + j] * k_vec[j];
            }
            red += k_vec[i] * s_ik;
        }
        post_m[t_idx] = prior_means[t_idx] + dm;
        post_v[t_idx] = (prior_vars[t_idx] - red).max(1e-8);
    }
    (post_m, post_v)
}

#[must_use]
pub fn pack_csr_matrix(rows: &[&SparseRow], dim: usize) -> CsrMatrix {
    let total_nnz: usize = rows.iter().map(|r| r.idx.len()).sum();
    let mut offsets = Vec::with_capacity(rows.len() + 1);
    let mut idx_buf = Vec::with_capacity(total_nnz);
    let mut val_buf = Vec::with_capacity(total_nnz);
    for r in rows {
        offsets.push(idx_buf.len());
        idx_buf.extend_from_slice(&r.idx);
        val_buf.extend_from_slice(&r.val);
    }
    offsets.push(idx_buf.len());
    CsrMatrix {
        n_rows: rows.len(),
        dim,
        offsets,
        idx_buf,
        val_buf,
    }
}

/// Strict SPD Cholesky inversion with NaN rejection and adaptive diagonal jitter escalation
/// (never silently clamps a NaN or zero pivot to `1e-9` and explodes off-diagonals by 31,600x!).
fn try_cholesky_invert(a_in: &[f64], d: usize) -> Option<Vec<f64>> {
    if d == 0 || a_in.len() < d * d || a_in[..d * d].iter().any(|v| !v.is_finite()) {
        return None;
    }
    let max_diag = (0..d)
        .map(|i| a_in[i * d + i].abs())
        .fold(0.0f64, f64::max)
        .max(1.0);
    let jitters = [0.0, 1e-10, 1e-8, 1e-6, 1e-4, 1e-2];
    let mut l = vec![0.0f64; d * d];
    for &j_rel in &jitters {
        let jitter = j_rel * max_diag;
        l.fill(0.0);
        let mut ok = true;
        'outer: for i in 0..d {
            for j in 0..=i {
                let mut sum = a_in[i * d + j];
                if i == j {
                    sum += jitter;
                }
                for k in 0..j {
                    sum -= l[i * d + k] * l[j * d + k];
                }
                if i == j {
                    if !sum.is_finite() || sum <= 1e-12 {
                        ok = false;
                        break 'outer;
                    }
                    l[i * d + j] = sum.sqrt();
                } else {
                    l[i * d + j] = sum / l[j * d + j];
                }
            }
        }
        if !ok {
            continue;
        }
        let mut l_inv = vec![0.0f64; d * d];
        for i in 0..d {
            l_inv[i * d + i] = 1.0 / l[i * d + i];
            for j in (i + 1)..d {
                let mut sum = 0.0;
                for k in i..j {
                    sum -= l[j * d + k] * l_inv[k * d + i];
                }
                l_inv[j * d + i] = sum / l[j * d + j];
            }
        }
        let mut inv = vec![0.0f64; d * d];
        for i in 0..d {
            for j in 0..=i {
                let mut sum = 0.0;
                for k in i..d {
                    sum += l_inv[k * d + i] * l_inv[k * d + j];
                }
                inv[i * d + j] = sum;
                inv[j * d + i] = sum;
            }
        }
        if inv.iter().all(|v| v.is_finite()) {
            return Some(inv);
        }
    }
    None
}

fn cholesky_invert(a_in: &[f64], d: usize) -> Vec<f64> {
    if let Some(inv) = try_cholesky_invert(a_in, d) {
        return inv;
    }
    // Safe diagonal ridge fallback if input was severely ill-conditioned or contained NaNs
    let mut diag_inv = vec![0.0f64; d * d];
    for i in 0..d {
        let diag = a_in.get(i * d + i).copied().unwrap_or(1.0);
        let safe_d = if diag.is_finite() && diag > 1e-6 {
            diag
        } else {
            1.0
        };
        diag_inv[i * d + i] = 1.0 / safe_d;
    }
    diag_inv
}

#[must_use]
pub fn quad_form_sparse(cov: &[f64], row: &SparseRow, d: usize) -> f64 {
    let m = row.idx.len();
    let mut qf = 0.0;
    for a in 0..m {
        let ia = usize::from(row.idx[a]);
        let va = row.val[a];
        let base = ia * d;
        qf += va * va * cov[base + ia];
        for b in (a + 1)..m {
            qf += 2.0 * va * row.val[b] * cov[base + usize::from(row.idx[b])];
        }
    }
    qf.max(0.0)
}

#[must_use]
pub fn fit_weighted_ridge_sparse(
    csr: &CsrMatrix,
    ys: &[f64],
    ses: &[f64],
    base_prior_sd: f64,
    feat_main_end: usize,
) -> RidgeFit {
    let d = csr.dim;
    let n = csr.n_rows;
    let base_tau2 = base_prior_sd * base_prior_sd;
    if n < 4 {
        let mut beta = vec![0.0f64; d];
        if n > 0 {
            beta[0] = ys.iter().sum::<f64>() / (n as f64);
        }
        let mut cov_beta = vec![0.0f64; d * d];
        for j in 0..d {
            cov_beta[j * d + j] = if j == 0 { base_tau2 } else { base_tau2 * 0.25 };
        }
        return RidgeFit {
            beta,
            cov_beta,
            tau2: base_tau2,
            dim: d,
            n_obs: n,
        };
    }

    let mut tau2 = base_tau2;
    let mut beta = vec![0.0f64; d];
    let mut cov_beta = vec![0.0f64; d * d];

    for pass in 0..2 {
        let mut xtwx = vec![0.0f64; d * d];
        let mut xtwy = vec![0.0f64; d];
        for i in 0..n {
            let se = ses[i];
            let w = 1.0 / (se * se + tau2);
            let y = ys[i];
            let start = csr.offsets[i];
            let end = csr.offsets[i + 1];
            for p in start..end {
                let ia = usize::from(csr.idx_buf[p]);
                let wva = w * csr.val_buf[p];
                xtwy[ia] += wva * y;
                let row_base = ia * d;
                xtwx[row_base + ia] += wva * csr.val_buf[p];
                for q in (p + 1)..end {
                    let ib = usize::from(csr.idx_buf[q]);
                    xtwx[row_base + ib] += wva * csr.val_buf[q];
                }
            }
        }
        for a in 0..d {
            for b in 0..a {
                xtwx[a * d + b] = xtwx[b * d + a];
            }
            let lam = if a == 0 {
                1e-4
            } else if a < feat_main_end {
                1.5 / base_tau2
            } else {
                6.0 / base_tau2
            };
            xtwx[a * d + a] += lam;
        }
        cov_beta = cholesky_invert(&xtwx, d);
        beta = vec![0.0f64; d];
        for (a, slot) in beta.iter_mut().enumerate().take(d) {
            let mut s = 0.0;
            let base = a * d;
            for b in 0..d {
                s += cov_beta[base + b] * xtwy[b];
            }
            *slot = s;
        }

        if pass == 0 && n >= 12 {
            let mut loo_var_sum = 0.0;
            let mut se2_sum = 0.0;
            for i in 0..n {
                let start = csr.offsets[i];
                let end = csr.offsets[i + 1];
                let mut pred = 0.0;
                let mut qf = 0.0;
                for p in start..end {
                    let ia = usize::from(csr.idx_buf[p]);
                    let va = csr.val_buf[p];
                    pred += va * beta[ia];
                    let base = ia * d;
                    qf += va * va * cov_beta[base + ia];
                    for q in (p + 1)..end {
                        qf += 2.0
                            * va
                            * csr.val_buf[q]
                            * cov_beta[base + usize::from(csr.idx_buf[q])];
                    }
                }
                let r = ys[i] - pred;
                let se = ses[i];
                let w = 1.0 / (se * se + tau2);
                let hii = (w * qf.max(0.0)).min(0.85);
                // Exact Woodbury identity: E[r_i^2] = (1 - h_ii) * (tau^2 + se_i^2),
                // so `r^2 / (1 - h_ii) - se^2` is unbiased for `tau^2` (NOT `r^2 / (1 - h_ii)^2`!).
                loo_var_sum += (r * r) / (1.0 - hii).max(0.15);
                se2_sum += se * se;
            }
            let raw_var = loo_var_sum / (n as f64) - se2_sum / (n as f64);
            tau2 = raw_var.clamp(base_tau2 * 0.25, base_tau2 * 4.0);
        }
    }

    RidgeFit {
        beta,
        cov_beta,
        tau2,
        dim: d,
        n_obs: n,
    }
}

#[must_use]
pub fn predict_ridge_sparse(fit: &RidgeFit, row: &SparseRow) -> (f64, f64) {
    let mut mean = 0.0;
    for (&i, &v) in row.idx.iter().zip(row.val.iter()) {
        mean += v * fit.beta[usize::from(i)];
    }
    let qf = quad_form_sparse(&fit.cov_beta, row, fit.dim);
    (mean, (fit.tau2 + qf).max(1e-8))
}

const MAX_STACK_RBF_KNOTS: usize = 8;

/// Precomputed target-axis basis (`z_p(t)` and Gaussian RBF knots `phi_k(t)`) across
/// `t_min..=t_max`, shared read-only across all configs during Stage 2.5 target-curve sweeps.
#[derive(Debug, Clone)]
pub struct TargetCurveBasis {
    pub t_min: i16,
    pub n_t: usize,
    pub n_rbf: usize,
    pub z_by_p: [Vec<f64>; 5],
    pub rbf_by_p: [Vec<[f64; MAX_STACK_RBF_KNOTS]>; 5],
}

impl TargetCurveBasis {
    #[must_use]
    pub fn new(spec: &FeaturePlanSpec, t_min: i16, t_max: i16) -> Self {
        let n_t = (t_max - t_min + 1).max(1) as usize;
        let n_rbf = spec.target_rbf_knots.len();
        let ls = spec.target_rbf_length_scale.max(0.25);
        let inv_2ls2 = 0.5 / (ls * ls);
        let z_by_p: [Vec<f64>; 5] = std::array::from_fn(|pi| {
            let p = PLAYERS[pi];
            (0..n_t)
                .map(|ti| {
                    let z = standardized_target_z(spec, p, t_min + (ti as i16));
                    if z.abs() > 1e-9 { z } else { 0.0 }
                })
                .collect()
        });
        let rbf_by_p = std::array::from_fn(|pi| {
            let mut rbf = vec![[0.0f64; MAX_STACK_RBF_KNOTS]; n_t];
            if n_rbf <= MAX_STACK_RBF_KNOTS {
                for (ti, slot) in rbf.iter_mut().enumerate() {
                    let coord = if spec.target_rbf_in_z_space {
                        z_by_p[pi][ti]
                    } else {
                        f64::from(t_min + (ti as i16))
                    };
                    for (k, &knot) in spec.target_rbf_knots.iter().enumerate() {
                        let d = coord - knot;
                        let bump = (-d * d * inv_2ls2).exp();
                        slot[k] = if bump > 1e-9 { bump } else { 0.0 };
                    }
                }
            }
            rbf
        });
        Self {
            t_min,
            n_t,
            n_rbf,
            z_by_p,
            rbf_by_p,
        }
    }
}

/// Bit-exact algebraic factorization of `predict_ridge_sparse` across all `t in t_min..=t_max`
/// for one `(ruleset, player_count, metric)`.
///
/// Exploits `x(t) = s + z(t)*g + sum_k phi_k(t)*r_k` where `s` (`static_ones`) and `g`
/// (`z_col` + `active_slope_cols`) are invariant across `t`: computes `(s, g, r)` covariance
/// blocks ONCE per `(config, p, metric)` (~300 ops) and evaluates each `t` in ~30 L1-register
/// FLOPs with zero heap allocations (~15-20x faster than calling `predict_ridge_sparse` per `t`).
#[allow(clippy::too_many_arguments)]
pub fn predict_ridge_target_curve_exact(
    fit: &RidgeFit,
    base: &RuleBaseFeatures,
    spec: &FeaturePlanSpec,
    pi: usize,
    basis: &TargetCurveBasis,
    lo: f64,
    hi: f64,
    out_mean: &mut Vec<f64>,
    out_var: &mut Vec<f64>,
) {
    out_mean.clear();
    out_var.clear();
    let n_t = basis.n_t;
    out_mean.reserve(n_t);
    out_var.reserve(n_t);

    let n_rbf = basis.n_rbf;
    if n_rbf > MAX_STACK_RBF_KNOTS {
        let p = PLAYERS[pi];
        for ti in 0..n_t {
            let row = eval_feature_sparse_from_base(spec, base, p, basis.t_min + (ti as i16));
            let (m, v) = predict_ridge_sparse(fit, &row);
            out_mean.push(m.clamp(lo, hi));
            out_var.push(v.max(1e-8));
        }
        return;
    }

    let dim = fit.dim;
    let beta = &fit.beta;
    let cov = &fit.cov_beta;
    let s_cols = &base.static_ones;

    // Collect `g` column indices (`z_col` if `use_cont_target` + `active_slope_cols`) on stack
    let mut g_buf = [0usize; 32];
    let mut g_len = 0usize;
    if spec.use_cont_target {
        g_buf[g_len] = usize::from(base.z_col);
        g_len += 1;
    }
    for &c in &base.active_slope_cols {
        if g_len < g_buf.len() {
            g_buf[g_len] = usize::from(c);
            g_len += 1;
        }
    }
    let g_cols = &g_buf[..g_len];
    let r0 = usize::from(base.rbf_start_col);

    // 1. Precompute static linear projections (once across all `t`)
    let mut m_s = 0.0;
    for &c in s_cols {
        m_s += beta[usize::from(c)];
    }
    let mut m_g = 0.0;
    for &c in g_cols {
        m_g += beta[c];
    }
    let mut m_r = [0.0f64; MAX_STACK_RBF_KNOTS];
    for (k, slot) in m_r.iter_mut().enumerate().take(n_rbf) {
        *slot = beta[r0 + k];
    }

    // 2. Precompute static quadratic blocks `v_ss`, `v_sg`, `v_gg`, `v_sr`, `v_gr`, `v_rr`
    let mut v_ss = 0.0;
    let mut v_sg = 0.0;
    let mut v_sr = [0.0f64; MAX_STACK_RBF_KNOTS];
    for (ai, &ca_u16) in s_cols.iter().enumerate() {
        let ca = usize::from(ca_u16);
        let row = ca * dim;
        v_ss += cov[row + ca];
        let mut s_pair = 0.0;
        for &cb_u16 in &s_cols[(ai + 1)..] {
            s_pair += cov[row + usize::from(cb_u16)];
        }
        v_ss += 2.0 * s_pair;
        for &cg in g_cols {
            v_sg += cov[row + cg];
        }
        for (k, slot) in v_sr.iter_mut().enumerate().take(n_rbf) {
            *slot += cov[row + r0 + k];
        }
    }

    let mut v_gg = 0.0;
    let mut v_gr = [0.0f64; MAX_STACK_RBF_KNOTS];
    for (ai, &ca) in g_cols.iter().enumerate() {
        let row = ca * dim;
        v_gg += cov[row + ca];
        let mut g_pair = 0.0;
        for &cb in &g_cols[(ai + 1)..] {
            g_pair += cov[row + cb];
        }
        v_gg += 2.0 * g_pair;
        for (k, slot) in v_gr.iter_mut().enumerate().take(n_rbf) {
            *slot += cov[row + r0 + k];
        }
    }

    let mut v_rr = [[0.0f64; MAX_STACK_RBF_KNOTS]; MAX_STACK_RBF_KNOTS];
    for (k, rk_row) in v_rr.iter_mut().enumerate().take(n_rbf) {
        let row = (r0 + k) * dim;
        for (l, cell) in rk_row.iter_mut().enumerate().take(n_rbf).skip(k) {
            *cell = cov[row + r0 + l];
        }
    }

    // 3. Evaluate all `n_t` integer targets in pure L1 registers!
    let zs = &basis.z_by_p[pi];
    let rbfs = &basis.rbf_by_p[pi];
    let tau2 = fit.tau2;
    for ti in 0..n_t {
        let z = zs[ti];
        let phi = &rbfs[ti];
        let mut mean = m_s + z * m_g;
        let mut qf = v_ss + z * (2.0 * v_sg + z * v_gg);
        for k in 0..n_rbf {
            let pk = phi[k];
            if pk == 0.0 {
                continue;
            }
            mean += pk * m_r[k];
            let mut rr_sum = pk * v_rr[k][k];
            for l in (k + 1)..n_rbf {
                rr_sum += 2.0 * phi[l] * v_rr[k][l];
            }
            qf += pk * (2.0 * (v_sr[k] + z * v_gr[k]) + rr_sum);
        }
        out_mean.push(mean.clamp(lo, hi));
        out_var.push((tau2 + qf).max(1e-8));
    }
}

#[must_use]
pub fn pack_beta_f32(beta: &[f64]) -> Vec<u8> {
    let mut out = Vec::with_capacity(beta.len() * 4);
    for &v in beta {
        out.extend_from_slice(&(v as f32).to_le_bytes());
    }
    out
}

#[must_use]
pub fn pack_cov_upper_f32(cov: &[f64], dim: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity((dim * (dim + 1) / 2) * 4);
    for i in 0..dim {
        let base = i * dim;
        for j in i..dim {
            out.extend_from_slice(&(cov[base + j] as f32).to_le_bytes());
        }
    }
    out
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn pick_coprime_stride(n: usize) -> usize {
    if n <= 2 {
        return 1;
    }
    let mut s = ((n as f64 * 0.618_033_988_75) as usize).max(1) | 1;
    while s < n && gcd(s, n) != 1 {
        s += 2;
    }
    if s < n { s } else { 1 }
}

fn dedup_strings(xs: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(xs.len());
    for s in xs {
        if seen.insert(s.clone()) {
            out.push(s.clone());
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct CartesianSpace {
    pub sweep_cfg: SweepConfig,
    pub boards: Vec<BoardId>,
    pub turns: Vec<String>,
    pub hazard_void_pairs: Vec<HazardVoidPair>,
    pub hmoves: Vec<String>,
    pub lucks: Vec<String>,
    pub sk_combos: Vec<SkCombo>,
    pub cmds: Vec<String>,
    pub decks: Vec<String>,
    pub move_steps: Vec<String>,
    pub power_uses: Vec<String>,
    pub fresh_hexes: Vec<String>,
    pub target_range: TargetRangeConfig,
    pub feature_plan: FeaturePlanSpec,
    pub per_board_total: usize,
    pub total_configs: usize,

    board_set: HashSet<BoardId>,
    turn_set: HashSet<String>,
    hv_map: HashMap<(String, String, String), usize>,
    hm_set: HashSet<String>,
    luck_set: HashSet<String>,
    sk_by_key: HashMap<String, usize>,
    cmd_set: HashSet<String>,
    deck_set: HashSet<String>,
    ms_set: HashSet<String>,
    pu_set: HashSet<String>,
    fh_set: HashSet<String>,
    coprime_stride: usize,
}

impl CartesianSpace {
    pub fn from_sweep_config(sweep_cfg: SweepConfig) -> Result<Self, String> {
        let mut boards = Vec::new();
        let mut board_set = HashSet::new();
        for b in &sweep_cfg.axes.board {
            let bid = BoardId::from_str_opt(b).ok_or_else(|| format!("unknown board: {b}"))?;
            if board_set.insert(bid) {
                boards.push(bid);
            }
        }
        if boards.is_empty() {
            return Err("SweepConfig must include at least 1 board".to_owned());
        }

        let turns = dedup_strings(&sweep_cfg.axes.turn_order);
        let hmoves = dedup_strings(&sweep_cfg.axes.hazard_move);
        let lucks = dedup_strings(&sweep_cfg.axes.luck);
        let cmds = dedup_strings(&sweep_cfg.axes.command);
        let decks: Vec<String> = dedup_strings(
            &sweep_cfg
                .axes
                .deck_exhaustion
                .iter()
                .map(|d| effective_deck_exhaustion(d).to_owned())
                .collect::<Vec<_>>(),
        );
        if turns.is_empty()
            || hmoves.is_empty()
            || lucks.is_empty()
            || cmds.is_empty()
            || decks.is_empty()
        {
            return Err("SweepConfig has an empty required axis".to_owned());
        }

        // Fail closed at the config boundary: validate every axis string upfront so an invalid
        // Sweep Designer edit is cleanly rejected by `maybe_reload` instead of panicking downstream!
        for t in &turns {
            if !matches!(t.as_str(), "move-first" | "play-then-move" | "choice") {
                return Err(format!("unknown turn_order: {t}"));
            }
        }
        for h in &hmoves {
            if !matches!(h.as_str(), "ricochet" | "ricochet-walls-stop-void" | "stop") {
                return Err(format!("unknown hazard_move: {h}"));
            }
        }
        for l in &lucks {
            if !matches!(
                l.as_str(),
                "draw2-keep3" | "draw3-keep3" | "replace-hand" | "top-deck-power"
            ) {
                return Err(format!("unknown luck: {l}"));
            }
        }
        for c in &cmds {
            if !matches!(c.as_str(), "canon5" | "canon3" | "pos3" | "pos5" | "hijack3") {
                return Err(format!("unknown command: {c}"));
            }
        }
        for d in &sweep_cfg.axes.deck_exhaustion {
            if !matches!(d.as_str(), "" | "reshuffle" | "reshuffle-sd" | "no-reshuffle-sd") {
                return Err(format!("unknown deck_exhaustion: {d}"));
            }
        }
        let move_steps: Vec<String> = if sweep_cfg.axes.move_steps.is_empty() {
            vec!["5".to_owned()]
        } else {
            for s in &sweep_cfg.axes.move_steps {
                if !matches!(s.as_str(), "" | "5") {
                    return Err(format!("unknown move_steps: {s}"));
                }
            }
            vec!["5".to_owned()]
        };
        let power_uses: Vec<String> = if sweep_cfg.axes.power_use.is_empty() {
            vec!["mandatory".to_owned()]
        } else {
            for s in &sweep_cfg.axes.power_use {
                if !matches!(s.as_str(), "" | "mandatory" | "optional") {
                    return Err(format!("unknown power_use: {s}"));
                }
            }
            dedup_strings(
                &sweep_cfg
                    .axes
                    .power_use
                    .iter()
                    .map(|s| effective_power_use(s).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        let fresh_hexes: Vec<String> = if sweep_cfg.axes.fresh_hex.is_empty() {
            vec!["off".to_owned()]
        } else {
            for s in &sweep_cfg.axes.fresh_hex {
                if !matches!(s.as_str(), "" | "off" | "once-per-turn" | "exclude-turn-start") {
                    return Err(format!("unknown fresh_hex: {s}"));
                }
            }
            dedup_strings(
                &sweep_cfg
                    .axes
                    .fresh_hex
                    .iter()
                    .map(|s| effective_fresh_hex(s).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        let goal_swap_list: Vec<String> = if sweep_cfg.axes.goal_swap.is_empty() {
            vec!["blind-top".to_owned()]
        } else {
            for s in &sweep_cfg.axes.goal_swap {
                if !matches!(s.as_str(), "" | "blind-top" | "draw2-pick1" | "crossroads3") {
                    return Err(format!("unknown goal_swap: {s}"));
                }
            }
            dedup_strings(
                &sweep_cfg
                    .axes
                    .goal_swap
                    .iter()
                    .map(|s| effective_goal_swap("optional-swap", s).to_owned())
                    .collect::<Vec<_>>(),
            )
        };

        let target_range = sweep_cfg.target_range;
        if target_range.min < 3
            || target_range.max > 50
            || target_range.min > target_range.max
            || !(1..=10).contains(&target_range.coarse_step)
        {
            return Err(format!(
                "invalid targetRange: min={}, max={}, coarseStep={} (expected 3 <= min <= max <= 50, step 1..=10)",
                target_range.min, target_range.max, target_range.coarse_step
            ));
        }

        let mut hazard_void_pairs = Vec::new();
        let mut hv_map = HashMap::new();
        for hazards in dedup_strings(&sweep_cfg.axes.hazards) {
            if !matches!(
                hazards.as_str(),
                "canonical" | "all-three" | "mismatch-only" | "physical-only"
            ) {
                return Err(format!("unknown hazards: {hazards}"));
            }
            for void_rule in dedup_strings(&sweep_cfg.axes.void_rule) {
                if !matches!(void_rule.as_str(), "optional-swap" | "auto-replace") {
                    return Err(format!("unknown void_rule: {void_rule}"));
                }
                let coherent = !(void_rule == "optional-swap" && is_zero_void_hazard(&hazards));
                if sweep_cfg.constraints.require_coherent && !coherent {
                    continue;
                }
                let gs_choices: Vec<String> = if void_rule == "optional-swap" {
                    goal_swap_list.clone()
                } else {
                    vec!["blind-top".to_owned()]
                };
                for gs in gs_choices {
                    hv_map.insert(
                        (hazards.clone(), void_rule.clone(), gs.clone()),
                        hazard_void_pairs.len(),
                    );
                    hazard_void_pairs.push(HazardVoidPair {
                        hazards: hazards.clone(),
                        void_rule: void_rule.clone(),
                        goal_swap: gs,
                        coherent,
                    });
                }
            }
        }
        if hazard_void_pairs.is_empty() {
            return Err("SweepConfig produced 0 valid hazard/void combinations".to_owned());
        }

        let sm_list = if sweep_cfg.axes.sanctuary_mode.is_empty() {
            vec!["perim-only".to_owned()]
        } else {
            dedup_strings(&sweep_cfg.axes.sanctuary_mode)
        };
        let kh_list = if sweep_cfg.axes.know_how_override.is_empty() {
            vec!["remove-only".to_owned()]
        } else {
            dedup_strings(&sweep_cfg.axes.know_how_override)
        };
        for sm in &sm_list {
            if !matches!(
                sm.as_str(),
                "perim-only" | "perim-inhab" | "self-and-perim" | "self-only" | "self-or-perim"
            ) {
                return Err(format!("unknown sanctuary_mode: {sm}"));
            }
        }
        for kh in &kh_list {
            if !matches!(kh.as_str(), "" | "remove-only" | "remove-and-draw") {
                return Err(format!("unknown know_how_override: {kh}"));
            }
        }
        let sm_slug = |m: &str| match m {
            "perim-only" => "po",
            "perim-inhab" => "pi",
            "self-and-perim" => "sp",
            "self-only" => "so",
            _ => "sr",
        };
        let kh_slug = |k: &str| if k == "remove-only" { "ro" } else { "rd" };

        let mut sk_combos = Vec::new();
        let mut sk_by_key = HashMap::new();
        for slot in dedup_strings(&sweep_cfg.axes.sanctuary_slot) {
            if slot == "none" {
                for kh in &kh_list {
                    let sk_key = format!("none|none|{}", effective_know_how("none", kh));
                    sk_by_key.insert(sk_key.clone(), sk_combos.len());
                    sk_combos.push(SkCombo {
                        slot: "none".to_owned(),
                        mode: "none".to_owned(),
                        kh_ov: kh.clone(),
                        slug: format!("none-{}", kh_slug(kh)),
                        sk_key,
                    });
                }
            } else if slot == "know-how" {
                for sm in &sm_list {
                    let sk_key = format!("know-how|{sm}|");
                    sk_by_key.insert(sk_key.clone(), sk_combos.len());
                    sk_combos.push(SkCombo {
                        slot: "know-how".to_owned(),
                        mode: sm.clone(),
                        kh_ov: String::new(),
                        slug: format!("kh-{}", sm_slug(sm)),
                        sk_key,
                    });
                }
            } else if slot == "deviance" {
                for sm in &sm_list {
                    for kh in &kh_list {
                        let sk_key =
                            format!("deviance|{sm}|{}", effective_know_how("deviance", kh));
                        sk_by_key.insert(sk_key.clone(), sk_combos.len());
                        sk_combos.push(SkCombo {
                            slot: "deviance".to_owned(),
                            mode: sm.clone(),
                            kh_ov: kh.clone(),
                            slug: format!("dev-{}-{}", sm_slug(sm), kh_slug(kh)),
                            sk_key,
                        });
                    }
                }
            } else {
                return Err(format!("unknown sanctuary_slot: {slot}"));
            }
        }
        if sk_combos.is_empty() {
            return Err("SweepConfig produced 0 valid sanctuary combinations".to_owned());
        }

        let active_hazards = dedup_strings(
            &hazard_void_pairs
                .iter()
                .map(|p| p.hazards.clone())
                .collect::<Vec<_>>(),
        );
        let active_voids = dedup_strings(
            &hazard_void_pairs
                .iter()
                .map(|p| p.void_rule.clone())
                .collect::<Vec<_>>(),
        );
        let active_goal_swaps = dedup_strings(
            &hazard_void_pairs
                .iter()
                .map(|p| p.goal_swap.clone())
                .collect::<Vec<_>>(),
        );
        let active_slots =
            dedup_strings(&sk_combos.iter().map(|s| s.slot.clone()).collect::<Vec<_>>());

        let boards_s: Vec<String> = boards
            .iter()
            .skip(1)
            .map(|b| b.as_str().to_owned())
            .collect();
        let turns_s: Vec<String> = turns.iter().skip(1).cloned().collect();
        let hazards_s: Vec<String> = active_hazards.iter().skip(1).cloned().collect();
        let voids_s: Vec<String> = active_voids.iter().skip(1).cloned().collect();
        let hmoves_s: Vec<String> = hmoves.iter().skip(1).cloned().collect();
        let lucks_s: Vec<String> = lucks.iter().skip(1).cloned().collect();
        let sks_s: Vec<String> = sk_combos.iter().skip(1).map(|s| s.sk_key.clone()).collect();
        let cmds_s: Vec<String> = cmds.iter().skip(1).cloned().collect();
        let decks_s: Vec<String> = decks.iter().skip(1).cloned().collect();
        let ms_s: Vec<String> = move_steps.iter().skip(1).cloned().collect();
        let pu_s: Vec<String> = power_uses.iter().skip(1).cloned().collect();
        let fh_s: Vec<String> = fresh_hexes.iter().skip(1).cloned().collect();
        let gs_s: Vec<String> = active_goal_swaps.iter().skip(1).cloned().collect();

        let feature_plan = build_feature_plan_spec(
            &boards_s,
            &turns_s,
            &hazards_s,
            &voids_s,
            &hmoves_s,
            &lucks_s,
            &sks_s,
            &cmds_s,
            &decks_s,
            &ms_s,
            &pu_s,
            &fh_s,
            &gs_s,
            &active_slots.iter().skip(1).cloned().collect::<Vec<_>>(),
            target_range,
        );

        let per_board_total = turns.len()
            * hazard_void_pairs.len()
            * hmoves.len()
            * lucks.len()
            * sk_combos.len()
            * cmds.len()
            * decks.len()
            * move_steps.len()
            * power_uses.len()
            * fresh_hexes.len();
        let total_configs = per_board_total * boards.len();
        let coprime_stride = pick_coprime_stride(per_board_total);

        let turn_set = turns.iter().cloned().collect();
        let hm_set = hmoves.iter().cloned().collect();
        let luck_set = lucks.iter().cloned().collect();
        let cmd_set = cmds.iter().cloned().collect();
        let deck_set = decks.iter().cloned().collect();
        let ms_set = move_steps.iter().cloned().collect();
        let pu_set = power_uses.iter().cloned().collect();
        let fh_set = fresh_hexes.iter().cloned().collect();

        Ok(Self {
            sweep_cfg,
            boards,
            turns,
            hazard_void_pairs,
            hmoves,
            lucks,
            sk_combos,
            cmds,
            decks,
            move_steps,
            power_uses,
            fresh_hexes,
            target_range,
            feature_plan,
            per_board_total,
            total_configs,
            board_set,
            turn_set,
            hv_map,
            hm_set,
            luck_set,
            sk_by_key,
            cmd_set,
            deck_set,
            ms_set,
            pu_set,
            fh_set,
            coprime_stride,
        })
    }

    /// Returns a `FeaturePlanSpec` v2 covering BOTH the active `SweepConfig` space AND any extra
    /// historical categorical values present in `wal_axes` (always keeping `self`'s active first
    /// value as the zero-coded reference category so historical WAL cells NEVER alias onto `axis[0]`).
    #[must_use]
    pub fn expand_feature_plan_for_wal<'a>(
        &self,
        wal_axes: impl Iterator<Item = &'a V7Axes>,
    ) -> FeaturePlanSpec {
        let mut extra_boards: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_turns: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_hazards: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_voids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_hmoves: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_lucks: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_sks: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_cmds: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_decks: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_ms: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_pu: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_fh: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_gs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_slots: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

        let ref_board = self.boards.first().map_or("open", |b| b.as_str());
        let ref_turn = self.turns.first().map_or("choice", String::as_str);
        let ref_hazard = self
            .hazard_void_pairs
            .first()
            .map_or("physical-only", |p| p.hazards.as_str());
        let ref_void = self
            .hazard_void_pairs
            .first()
            .map_or("optional-swap", |p| p.void_rule.as_str());
        let ref_gs = self
            .hazard_void_pairs
            .first()
            .map_or("blind-top", |p| p.goal_swap.as_str());
        let ref_hmove = self.hmoves.first().map_or("ricochet", String::as_str);
        let ref_luck = self.lucks.first().map_or("draw2-keep3", String::as_str);
        let ref_sk = self
            .sk_combos
            .first()
            .map_or("know-how|self-and-perim|", |s| s.sk_key.as_str());
        let ref_slot = self
            .sk_combos
            .first()
            .map_or("know-how", |s| s.slot.as_str());
        let ref_cmd = self.cmds.first().map_or("canon5", String::as_str);
        let ref_deck = self.decks.first().map_or("reshuffle", String::as_str);
        let ref_ms = self.move_steps.first().map_or("5", String::as_str);
        let ref_pu = self.power_uses.first().map_or("mandatory", String::as_str);
        let ref_fh = self.fresh_hexes.first().map_or("off", String::as_str);

        let base = &self.feature_plan;
        for ax in wal_axes {
            if ax.board != ref_board && !base.boards.iter().any(|s| s == &ax.board) {
                extra_boards.insert(ax.board.clone());
            }
            if ax.turn_order != ref_turn && !base.turns.iter().any(|s| s == &ax.turn_order) {
                extra_turns.insert(ax.turn_order.clone());
            }
            if ax.hazards != ref_hazard && !base.hazards.iter().any(|s| s == &ax.hazards) {
                extra_hazards.insert(ax.hazards.clone());
            }
            if ax.void_rule != ref_void && !base.voids.iter().any(|s| s == &ax.void_rule) {
                extra_voids.insert(ax.void_rule.clone());
            }
            if ax.hazard_move != ref_hmove && !base.hmoves.iter().any(|s| s == &ax.hazard_move) {
                extra_hmoves.insert(ax.hazard_move.clone());
            }
            if ax.luck != ref_luck && !base.lucks.iter().any(|s| s == &ax.luck) {
                extra_lucks.insert(ax.luck.clone());
            }
            let sk_key = format!(
                "{}|{}|{}",
                ax.sanctuary_slot,
                ax.sanctuary_mode,
                effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
            );
            if sk_key != ref_sk && !base.sks.iter().any(|s| s == &sk_key) {
                extra_sks.insert(sk_key);
            }
            if ax.sanctuary_slot != ref_slot {
                extra_slots.insert(ax.sanctuary_slot.clone());
            }
            if ax.command != ref_cmd && !base.cmds.iter().any(|s| s == &ax.command) {
                extra_cmds.insert(ax.command.clone());
            }
            let deck_key = effective_deck_exhaustion(&ax.deck_exhaustion);
            if deck_key != ref_deck && !base.decks.iter().any(|s| s == deck_key) {
                extra_decks.insert(deck_key.to_owned());
            }
            let ms_key = effective_move_steps(&ax.move_steps);
            if ms_key != ref_ms && !base.move_steps.iter().any(|s| s == ms_key) {
                extra_ms.insert(ms_key.to_owned());
            }
            let pu_key = effective_power_use(&ax.power_use);
            if pu_key != ref_pu && !base.power_uses.iter().any(|s| s == pu_key) {
                extra_pu.insert(pu_key.to_owned());
            }
            let fh_key = effective_fresh_hex(&ax.fresh_hex);
            if fh_key != ref_fh && !base.fresh_hexes.iter().any(|s| s == fh_key) {
                extra_fh.insert(fh_key.to_owned());
            }
            let gs_key = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
            if gs_key != ref_gs && !base.goal_swaps.iter().any(|s| s == gs_key) {
                extra_gs.insert(gs_key.to_owned());
            }
        }

        if extra_boards.is_empty()
            && extra_turns.is_empty()
            && extra_hazards.is_empty()
            && extra_voids.is_empty()
            && extra_hmoves.is_empty()
            && extra_lucks.is_empty()
            && extra_sks.is_empty()
            && extra_cmds.is_empty()
            && extra_decks.is_empty()
            && extra_ms.is_empty()
            && extra_pu.is_empty()
            && extra_fh.is_empty()
            && extra_gs.is_empty()
        {
            return base.clone();
        }

        let extend = |active: &[String], extra: std::collections::BTreeSet<String>| -> Vec<String> {
            let mut out = active.to_vec();
            out.extend(extra);
            out
        };
        let active_slots = dedup_strings(
            &self
                .sk_combos
                .iter()
                .map(|s| s.slot.clone())
                .collect::<Vec<_>>(),
        );
        let mut slots_s: Vec<String> = active_slots.iter().skip(1).cloned().collect();
        for s in extra_slots {
            if !slots_s.iter().any(|x| x == &s) {
                slots_s.push(s);
            }
        }

        build_feature_plan_spec(
            &extend(&base.boards, extra_boards),
            &extend(&base.turns, extra_turns),
            &extend(&base.hazards, extra_hazards),
            &extend(&base.voids, extra_voids),
            &extend(&base.hmoves, extra_hmoves),
            &extend(&base.lucks, extra_lucks),
            &extend(&base.sks, extra_sks),
            &extend(&base.cmds, extra_cmds),
            &extend(&base.decks, extra_decks),
            &extend(&base.move_steps, extra_ms),
            &extend(&base.power_uses, extra_pu),
            &extend(&base.fresh_hexes, extra_fh),
            &extend(&base.goal_swaps, extra_gs),
            &slots_s,
            self.target_range,
        )
    }

    #[must_use]
    pub fn canonical_sweep_config_for_meta(&self) -> SweepConfig {
        let mut cfg = self.sweep_cfg.clone();
        cfg.axes.deck_exhaustion = dedup_strings(
            &cfg.axes
                .deck_exhaustion
                .iter()
                .map(|d| effective_deck_exhaustion(d).to_owned())
                .collect::<Vec<_>>(),
        );
        cfg.axes.target_ladders.clear();
        cfg.target_ladders.clear();
        cfg
    }

    #[must_use]
    pub fn board_weights(&self) -> HashMap<BoardId, f64> {
        let mut out = HashMap::new();
        let has_open = self.boards.contains(&BoardId::Open);
        let pms: Vec<BoardId> = self
            .boards
            .iter()
            .copied()
            .filter(|&b| b != BoardId::Open)
            .collect();
        if has_open && !pms.is_empty() {
            let ow = self.sweep_cfg.sampler.open_weight.clamp(0.05, 0.95);
            out.insert(BoardId::Open, ow);
            let each = (1.0 - ow) / (pms.len() as f64);
            for b in pms {
                out.insert(b, each);
            }
        } else {
            let each = 1.0 / (self.boards.len().max(1) as f64);
            for &b in &self.boards {
                out.insert(b, each);
            }
        }
        out
    }

    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn make_config(
        &self,
        board: BoardId,
        turn_order: &str,
        hv: &HazardVoidPair,
        hazard_move: &str,
        luck: &str,
        sk: &SkCombo,
        command: &str,
        deck_exhaustion: &str,
        move_steps: &str,
        power_use: &str,
        fresh_hex: &str,
    ) -> GridConfig {
        let mut targets_by_p = [0i16; 7];
        for (p, def) in [(2, 24), (3, 20), (4, 18), (5, 16), (6, 15)] {
            targets_by_p[p] = def.clamp(self.target_range.min, self.target_range.max);
        }
        let eff_deck = effective_deck_exhaustion(deck_exhaustion);
        let eff_ms = effective_move_steps(move_steps);
        let eff_pu = effective_power_use(power_use);
        let eff_fh = effective_fresh_hex(fresh_hex);
        let eff_gs = effective_goal_swap(&hv.void_rule, &hv.goal_swap);
        let mut axes = V7Axes {
            board: board.as_str().to_owned(),
            turn_order: turn_order.to_owned(),
            hazards: hv.hazards.clone(),
            void_rule: hv.void_rule.clone(),
            hazard_move: hazard_move.to_owned(),
            luck: luck.to_owned(),
            sanctuary_slot: sk.slot.clone(),
            sanctuary_mode: sk.mode.clone(),
            command: command.to_owned(),
            rules_weight: 0,
            know_how_override: sk.kh_ov.clone(),
            target_offset: 0,
            deck_exhaustion: if eff_deck == "no-reshuffle-sd" {
                "no-reshuffle-sd".to_owned()
            } else {
                String::new()
            },
            move_steps: eff_ms.to_owned(),
            power_use: eff_pu.to_owned(),
            fresh_hex: eff_fh.to_owned(),
            goal_swap: eff_gs.to_owned(),
        };
        axes.rules_weight = count_rules_weight(&axes);

        let v_slug = if hv.void_rule == "optional-swap" {
            "os"
        } else {
            "ar"
        };
        let hm_slug = match hazard_move {
            "stop" => "st",
            "ricochet" => "rc",
            _ => "rw",
        };
        let lk_slug = match luck {
            "draw3-keep3" => "d3",
            "draw2-keep3" => "d2",
            "top-deck-power" => "td",
            _ => "rh",
        };
        let nosd = if eff_deck == "no-reshuffle-sd" {
            "-nosd"
        } else {
            ""
        };
        let ms_slug = if eff_ms == "5" { "" } else { eff_ms };
        let ms_part = if ms_slug.is_empty() {
            String::new()
        } else {
            format!("-s{ms_slug}")
        };
        let pu_part = if eff_pu == "optional" { "-optp" } else { "" };
        let fh_part = match eff_fh {
            "once-per-turn" => "-fh1",
            "exclude-turn-start" => "-fhx",
            _ => "",
        };
        let gs_part = match eff_gs {
            "draw2-pick1" => "-gd2",
            "crossroads3" => "-gc3",
            _ => "",
        };
        let id = format!(
            "v10-{}-{turn_order}-{}-{v_slug}-{hm_slug}-{lk_slug}-{}-{command}{nosd}{ms_part}{pu_part}{fh_part}{gs_part}-opt",
            board.as_str(),
            hv.hazards,
            sk.slug,
        );
        let target_seg = "opt".to_owned();
        let key = full_key(&axes, &target_seg);
        let label = format_decoupled_label(&axes, board, &targets_by_p);
        let ruleset = build_ruleset_from_axes(&axes);
        let sparse = eval_feature_sparse_avg(&self.feature_plan, &axes, &targets_by_p);
        GridConfig {
            idx: 0,
            id,
            key,
            label,
            board,
            ladder_id: target_seg.clone(),
            target_seg,
            targets_by_p,
            coherent: hv.coherent,
            axes,
            ruleset,
            sparse,
        }
    }

    #[must_use]
    pub fn decode_index(&self, board: BoardId, mut rem: usize) -> GridConfig {
        let i_fh = rem % self.fresh_hexes.len();
        rem /= self.fresh_hexes.len();
        let i_pu = rem % self.power_uses.len();
        rem /= self.power_uses.len();
        let i_ms = rem % self.move_steps.len();
        rem /= self.move_steps.len();
        let i_deck = rem % self.decks.len();
        rem /= self.decks.len();
        let i_cmd = rem % self.cmds.len();
        rem /= self.cmds.len();
        let i_sk = rem % self.sk_combos.len();
        rem /= self.sk_combos.len();
        let i_luck = rem % self.lucks.len();
        rem /= self.lucks.len();
        let i_hm = rem % self.hmoves.len();
        rem /= self.hmoves.len();
        let i_hv = rem % self.hazard_void_pairs.len();
        rem /= self.hazard_void_pairs.len();
        let i_turn = rem % self.turns.len();

        self.make_config(
            board,
            &self.turns[i_turn],
            &self.hazard_void_pairs[i_hv],
            &self.hmoves[i_hm],
            &self.lucks[i_luck],
            &self.sk_combos[i_sk],
            &self.cmds[i_cmd],
            &self.decks[i_deck],
            &self.move_steps[i_ms],
            &self.power_uses[i_pu],
            &self.fresh_hexes[i_fh],
        )
    }

    #[must_use]
    pub fn enumerate_all(&self) -> Vec<GridConfig> {
        let mut out = Vec::with_capacity(self.total_configs);
        for &bd in &self.boards {
            for i in 0..self.per_board_total {
                out.push(self.decode_index(bd, i));
            }
        }
        out
    }

    #[must_use]
    pub fn parse_active_key(&self, key: &str) -> Option<GridConfig> {
        let segs: Vec<&str> = key.split('|').collect();
        if segs.len() != 12 && segs.len() != 16 {
            return None;
        }
        let board = BoardId::from_str_opt(segs[0])?;
        if !self.board_set.contains(&board) || !self.turn_set.contains(segs[1]) {
            return None;
        }
        let (ms_raw, pu_raw, fh_raw, gs_raw) = if segs.len() == 16 {
            (segs[11], segs[12], segs[13], segs[14])
        } else {
            ("5", "mandatory", "off", "blind-top")
        };
        let eff_ms = effective_move_steps(ms_raw);
        let eff_pu = effective_power_use(pu_raw);
        let eff_fh = effective_fresh_hex(fh_raw);
        let eff_gs = effective_goal_swap(segs[3], gs_raw);
        let hv_idx = *self
            .hv_map
            .get(&(segs[2].to_owned(), segs[3].to_owned(), eff_gs.to_owned()))?;
        if !self.hm_set.contains(segs[4]) || !self.luck_set.contains(segs[5]) {
            return None;
        }
        let sk_key = format!(
            "{}|{}|{}",
            segs[6],
            segs[7],
            effective_know_how(segs[6], segs[9])
        );
        let sk_idx = *self.sk_by_key.get(&sk_key)?;
        if !self.cmd_set.contains(segs[8]) {
            return None;
        }
        let eff_deck = effective_deck_exhaustion(segs[10]);
        if !self.deck_set.contains(eff_deck)
            || !self.ms_set.contains(eff_ms)
            || !self.pu_set.contains(eff_pu)
            || !self.fh_set.contains(eff_fh)
        {
            return None;
        }
        Some(self.make_config(
            board,
            segs[1],
            &self.hazard_void_pairs[hv_idx],
            segs[4],
            segs[5],
            &self.sk_combos[sk_idx],
            segs[8],
            eff_deck,
            eff_ms,
            eff_pu,
            eff_fh,
        ))
    }

    #[must_use]
    pub fn find_active_measured_configs<'a>(
        &self,
        rows: impl Iterator<Item = &'a V7LabRow>,
    ) -> Vec<GridConfig> {
        let mut out: HashMap<String, GridConfig> = HashMap::new();
        for row in rows {
            if row.games_per_match == 0 {
                continue;
            }
            let ax = &row.axes;
            let Some(board) = BoardId::from_str_opt(&ax.board) else {
                continue;
            };
            if !self.board_set.contains(&board) || !self.turn_set.contains(&ax.turn_order) {
                continue;
            }
            let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
            let Some(&hv_idx) = self.hv_map.get(&(
                ax.hazards.clone(),
                ax.void_rule.clone(),
                eff_gs.to_owned(),
            )) else {
                continue;
            };
            if !self.hm_set.contains(&ax.hazard_move) || !self.luck_set.contains(&ax.luck) {
                continue;
            }
            let sk_key = format!(
                "{}|{}|{}",
                ax.sanctuary_slot,
                ax.sanctuary_mode,
                effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
            );
            let Some(&sk_idx) = self.sk_by_key.get(&sk_key) else {
                continue;
            };
            if !self.cmd_set.contains(&ax.command) {
                continue;
            }
            let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);
            let eff_ms = effective_move_steps(&ax.move_steps);
            let eff_pu = effective_power_use(&ax.power_use);
            let eff_fh = effective_fresh_hex(&ax.fresh_hex);
            if !self.deck_set.contains(eff_deck)
                || !self.ms_set.contains(eff_ms)
                || !self.pu_set.contains(eff_pu)
                || !self.fh_set.contains(eff_fh)
            {
                continue;
            }
            let cfg = self.make_config(
                board,
                &ax.turn_order,
                &self.hazard_void_pairs[hv_idx],
                &ax.hazard_move,
                &ax.luck,
                &self.sk_combos[sk_idx],
                &ax.command,
                eff_deck,
                eff_ms,
                eff_pu,
                eff_fh,
            );
            out.entry(cfg.key.clone()).or_insert(cfg);
        }
        out.into_values().collect()
    }

    #[must_use]
    pub fn one_edit_neighbors(&self, cfg: &GridConfig) -> Vec<GridConfig> {
        let ax = &cfg.axes;
        let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
        let Some(&hv_idx) =
            self.hv_map
                .get(&(ax.hazards.clone(), ax.void_rule.clone(), eff_gs.to_owned()))
        else {
            return Vec::new();
        };
        let sk_key = format!(
            "{}|{}|{}",
            ax.sanctuary_slot,
            ax.sanctuary_mode,
            effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
        );
        let Some(&sk_idx) = self.sk_by_key.get(&sk_key) else {
            return Vec::new();
        };
        let hv_cur = &self.hazard_void_pairs[hv_idx];
        let sk_cur = &self.sk_combos[sk_idx];
        let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);
        let eff_ms = effective_move_steps(&ax.move_steps);
        let eff_pu = effective_power_use(&ax.power_use);
        let eff_fh = effective_fresh_hex(&ax.fresh_hex);

        let mut seen = HashSet::new();
        seen.insert(cfg.key.clone());
        let mut out = Vec::new();
        let mut push = |c: GridConfig| {
            if seen.insert(c.key.clone()) {
                out.push(c);
            }
        };

        for &bd in &self.boards {
            if bd != cfg.board {
                push(self.make_config(
                    bd,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for to in &self.turns {
            if to != &ax.turn_order {
                push(self.make_config(
                    cfg.board,
                    to,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for hv in &self.hazard_void_pairs {
            let diffs = u8::from(hv.hazards != ax.hazards)
                + u8::from(hv.void_rule != ax.void_rule)
                + u8::from(hv.goal_swap != eff_gs);
            if diffs == 1 || (hv.hazards == ax.hazards && hv.void_rule != ax.void_rule) {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for hm in &self.hmoves {
            if hm != &ax.hazard_move {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    hm,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for lk in &self.lucks {
            if lk != &ax.luck {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    lk,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for sk in &self.sk_combos {
            if sk.sk_key != sk_cur.sk_key {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for cmd in &self.cmds {
            if cmd != &ax.command {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    cmd,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for dk in &self.decks {
            if dk != eff_deck {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    dk,
                    eff_ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for ms in &self.move_steps {
            if ms != eff_ms {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    ms,
                    eff_pu,
                    eff_fh,
                ));
            }
        }
        for pu in &self.power_uses {
            if pu != eff_pu {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    pu,
                    eff_fh,
                ));
            }
        }
        for fh in &self.fresh_hexes {
            if fh != eff_fh {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    eff_ms,
                    eff_pu,
                    fh,
                ));
            }
        }
        out
    }

    pub fn sample_unmeasured(
        &self,
        board: BoardId,
        exclude_keys: &HashSet<String>,
        rng: &mut Mulberry32,
    ) -> Option<GridConfig> {
        let n = self.per_board_total;
        if n == 0 {
            return None;
        }
        for _ in 0..32 {
            let idx = (rng.next_f64() * (n as f64)) as usize % n;
            let cfg = self.decode_index(board, idx);
            if !exclude_keys.contains(&cfg.key) {
                return Some(cfg);
            }
        }
        let start = (rng.next_f64() * (n as f64)) as usize % n;
        let max_scan = n.min(4096);
        for step in 0..max_scan {
            let idx = (start + step * self.coprime_stride) % n;
            let cfg = self.decode_index(board, idx);
            if !exclude_keys.contains(&cfg.key) {
                return Some(cfg);
            }
        }
        None
    }
}

pub const NUM_METRICS: usize = 22;

/// Compiler-checked domain enum for all 22 per-cell telemetry metrics, eliminating
/// raw magic indices (`0..22`) and wildcard catch-alls in SE / scoring code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MetricId {
    ExpMinusClb = 0,
    ClbMinusPol = 1,
    Kl = 2,
    QSpread = 3,
    Turns = 4,
    P95 = 5,
    Cv = 6,
    SdPlusDraw = 7,
    LateLc = 8,
    Close2nd = 9,
    MidLift = 10,
    RuMargin = 11,
    UnclampLoss = 12,
    ScoringRate = 13,
    SeatSkewExcess = 14,
    MinHp = 15,
    MaxFizzle = 16,
    BtSpread = 17,
    VoidLive = 18,
    Ded = 19,
    DeadEnds = 20,
    Voids = 21,
}

impl MetricId {
    pub const ALL: [Self; NUM_METRICS] = [
        Self::ExpMinusClb,
        Self::ClbMinusPol,
        Self::Kl,
        Self::QSpread,
        Self::Turns,
        Self::P95,
        Self::Cv,
        Self::SdPlusDraw,
        Self::LateLc,
        Self::Close2nd,
        Self::MidLift,
        Self::RuMargin,
        Self::UnclampLoss,
        Self::ScoringRate,
        Self::SeatSkewExcess,
        Self::MinHp,
        Self::MaxFizzle,
        Self::BtSpread,
        Self::VoidLive,
        Self::Ded,
        Self::DeadEnds,
        Self::Voids,
    ];

    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    #[must_use]
    pub const fn from_index(idx: usize) -> Option<Self> {
        if idx < NUM_METRICS {
            Some(Self::ALL[idx])
        } else {
            None
        }
    }

    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ExpMinusClb => "exp_minus_clb",
            Self::ClbMinusPol => "clb_minus_pol",
            Self::Kl => "kl",
            Self::QSpread => "q_spread",
            Self::Turns => "turns",
            Self::P95 => "p95",
            Self::Cv => "cv",
            Self::SdPlusDraw => "sd_plus_draw",
            Self::LateLc => "late_lc",
            Self::Close2nd => "close_2nd",
            Self::MidLift => "mid_lift",
            Self::RuMargin => "ru_margin",
            Self::UnclampLoss => "unclamp_loss",
            Self::ScoringRate => "scoring_rate",
            Self::SeatSkewExcess => "seat_skew_excess",
            Self::MinHp => "min_hp",
            Self::MaxFizzle => "max_fizzle",
            Self::BtSpread => "bt_spread",
            Self::VoidLive => "void_live",
            Self::Ded => "ded",
            Self::DeadEnds => "dead_ends",
            Self::Voids => "voids",
        }
    }

    #[inline]
    #[must_use]
    pub const fn bounds(self) -> (f64, f64) {
        METRIC_BOUNDS[self.index()]
    }

    #[inline]
    #[must_use]
    pub const fn prior_sd(self) -> f64 {
        METRIC_BASE_PRIOR_SD[self.index()]
    }

    #[inline]
    #[must_use]
    pub const fn default_val(self) -> f64 {
        METRIC_DEFAULTS[self.index()]
    }
}

/// Zero-cost typed fixed-length array indexed by [`MetricId`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetricVec<T>(pub [T; NUM_METRICS]);

impl<T> std::ops::Index<MetricId> for MetricVec<T> {
    type Output = T;
    #[inline]
    fn index(&self, id: MetricId) -> &Self::Output {
        &self.0[id.index()]
    }
}

impl<T> std::ops::IndexMut<MetricId> for MetricVec<T> {
    #[inline]
    fn index_mut(&mut self, id: MetricId) -> &mut Self::Output {
        &mut self.0[id.index()]
    }
}

impl<T> From<[T; NUM_METRICS]> for MetricVec<T> {
    #[inline]
    fn from(arr: [T; NUM_METRICS]) -> Self {
        Self(arr)
    }
}

/// Compiler-checked player count (`2P..=6P`) eliminating dead `[0..=1]` slots in `[T; 7]` arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum PlayerCount {
    P2 = 2,
    P3 = 3,
    P4 = 4,
    P5 = 5,
    P6 = 6,
}

impl PlayerCount {
    pub const ALL: [Self; 5] = [Self::P2, Self::P3, Self::P4, Self::P5, Self::P6];

    #[inline]
    #[must_use]
    pub const fn from_usize(p: usize) -> Option<Self> {
        match p {
            2 => Some(Self::P2),
            3 => Some(Self::P3),
            4 => Some(Self::P4),
            5 => Some(Self::P5),
            6 => Some(Self::P6),
            _ => None,
        }
    }

    #[inline]
    #[must_use]
    pub const fn as_usize(self) -> usize {
        self as usize
    }

    #[inline]
    #[must_use]
    pub const fn idx(self) -> usize {
        (self as usize) - 2
    }

    #[inline]
    #[must_use]
    pub const fn canon_target(self) -> i16 {
        match self {
            Self::P2 => 24,
            Self::P3 => 20,
            Self::P4 => 18,
            Self::P5 => 16,
            Self::P6 => 15,
        }
    }

    /// Extreme-value SE multiplier for `max_seat_skew = max_{s=1..p} |w_s - 1/p|`.
    #[inline]
    #[must_use]
    pub const fn seat_ev_mult(self) -> f64 {
        match self {
            Self::P2 => 1.00,
            Self::P3 => 1.25,
            Self::P4 => 1.40,
            Self::P5 => 1.50,
            Self::P6 => 1.60,
        }
    }
}

/// Zero-cost 5-slot array indexed directly by [`PlayerCount`] (`2P..=6P`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerPlayer<T>(pub [T; 5]);

impl<T> std::ops::Index<PlayerCount> for PerPlayer<T> {
    type Output = T;
    #[inline]
    fn index(&self, p: PlayerCount) -> &Self::Output {
        &self.0[p.idx()]
    }
}

impl<T> std::ops::IndexMut<PlayerCount> for PerPlayer<T> {
    #[inline]
    fn index_mut(&mut self, p: PlayerCount) -> &mut Self::Output {
        &mut self.0[p.idx()]
    }
}

pub const METRIC_NAMES: [&str; NUM_METRICS] = [
    "exp_minus_clb",
    "clb_minus_pol",
    "kl",
    "q_spread",
    "turns",
    "p95",
    "cv",
    "sd_plus_draw",
    "late_lc",
    "close_2nd",
    "mid_lift",
    "ru_margin",
    "unclamp_loss",
    "scoring_rate",
    "seat_skew_excess",
    "min_hp",
    "max_fizzle",
    "bt_spread",
    "void_live",
    "ded",
    "dead_ends",
    "voids",
];

pub const METRIC_BOUNDS: [(f64, f64); NUM_METRICS] = [
    (-0.5, 1.0),
    (-0.5, 1.0),
    (0.0, 2.5),
    (0.0, 0.5),
    (12.0, 140.0),
    (18.0, 200.0),
    (0.05, 1.0),
    (0.0, 1.0),
    (0.0, 15.0),
    (0.0, 1.0),
    (0.5, 4.0),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.0, 0.5),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.2, 6.0),
    (0.0, 15.0),
    (0.0, 15.0),
    (0.0, 20.0),
    (0.0, 20.0),
];

pub const METRIC_BASE_PRIOR_SD: [f64; NUM_METRICS] = [
    0.14, 0.14, 0.06, 0.025, 4.5, 9.0, 0.05, 0.04, 0.7, 0.08, 0.25, 0.05, 0.04, 0.06, 0.04, 0.08,
    0.025, 0.45, 0.35, 0.2, 0.7, 0.8,
];

pub const METRIC_DEFAULTS: [f64; NUM_METRICS] = [
    0.45, 0.55, 0.25, 0.08, 38.0, 62.0, 0.05, 0.05, 2.5, 0.5, 1.7, 0.05, 0.05, 0.48, 0.05, 0.35,
    0.05, 1.6, 0.05, 0.05, 0.05, 0.05,
];

/// Converts a measured cell row into the 22-metric surrogate vector, shrinking binomial
/// `max_seat_skew` using the exact `sym_games` denominator (critical under Phase 3 Neyman
/// tapering where `ec_games > sym_games`).
#[must_use]
pub fn cell_to_metrics(r: &V7LabRow, sym_games: usize) -> [f64; NUM_METRICS] {
    let fair = 1.0 / (r.players as f64);
    let sym_n = if sym_games > 0 {
        sym_games
    } else {
        r.games_per_match
    };
    let seat_ev_mult = PlayerCount::from_usize(r.players)
        .map_or(1.60, PlayerCount::seat_ev_mult);
    let null_seat_se = ((fair * (1.0 - fair)) / (sym_n.max(1) as f64)).sqrt() * seat_ev_mult;
    [
        f64::from(r.exp_minus_clb_rank),
        f64::from(r.clb_minus_pol_rank),
        f64::from(r.avg_kl_policy_prior),
        f64::from(r.avg_q_spread),
        f64::from(r.avg_turns),
        f64::from(r.p95_turns),
        f64::from(r.turns_cv),
        (f64::from(r.sd_rate) + f64::from(r.draw_rate)).min(1.0),
        f64::from(r.avg_late_lead_changes),
        f64::from(r.second_half_close_tension),
        f64::from(r.midpoint_leader_conversion_lift),
        f64::from(r.avg_runner_up_margin),
        f64::from(r.unclamped_punished_turn_rate),
        f64::from(r.scoring_turn_rate),
        (f64::from(r.max_seat_skew) - null_seat_se).max(0.0),
        f64::from(r.min_power_hand_play_ratio),
        f64::from(r.max_power_fizzle_rate),
        f64::from(r.power_bt_spread),
        f64::from(r.void_rate_when_goal_live),
        f64::from(r.dead_end_dodge_rate),
        f64::from(r.avg_dead_ends),
        f64::from(r.avg_voids),
    ]
}

#[must_use]
pub fn row_to_metrics(r: &V7LabRow) -> [f64; NUM_METRICS] {
    cell_to_metrics(r, r.games_per_match)
}

/// Smooth conjugate Empirical-Bayes block SE (`nu0 = 3.0`) eliminating the discontinuous
/// `block_count >= 3` cutoff that previously discarded empirical SE on 71.7% of 5P cells.
#[inline]
#[must_use]
pub fn empirical_bayes_block_se(
    emp_se: Option<f64>,
    block_count: usize,
    prior_block_sd: f64,
    floor: f64,
) -> f64 {
    const NU0: f64 = 3.0;
    let s0_sq = prior_block_sd * prior_block_sd;
    if block_count == 0 {
        return f64::INFINITY;
    }
    let b = block_count as f64;
    if let Some(se) = emp_se
        && block_count >= 2
        && se.is_finite()
    {
        // emp_se = sqrt(s_hat^2 / B) => s_hat^2 = emp_se^2 * B
        let s_hat_sq = se * se * b;
        let s_eb_sq = (NU0 * s0_sq + (b - 1.0) * s_hat_sq) / (NU0 + b - 1.0);
        (s_eb_sq / b).sqrt().max(floor)
    } else {
        (s0_sq / b).sqrt().max(floor)
    }
}

#[must_use]
pub fn sampling_se_for_metric_id(
    metric: MetricId,
    u: &crate::bayes_worker::CellUncertaintySummary,
    players: usize,
) -> f64 {
    let sym_n = if u.sym_games > 0 {
        u.sym_games
    } else {
        u.games_per_match
    };
    let ec_n = if u.ec_games > 0 {
        u.ec_games
    } else if u.sym_games == 0 {
        u.games_per_match
    } else {
        0
    };
    let cp_n = if u.cp_games > 0 {
        u.cp_games
    } else if u.sym_games == 0 {
        u.games_per_match
    } else {
        0
    };
    let n = (sym_n.max(1)) as f64;
    let sqrt_n = n.sqrt();
    let beta_se = |cnt: u64, den: u64| -> f64 {
        if den == 0 {
            return f64::INFINITY;
        }
        let clamped = cnt.min(den);
        let p_hat = ((clamped as f64) + 0.5) / ((den as f64) + 1.0);
        ((p_hat * (1.0 - p_hat)).max(0.0) / ((den as f64) + 2.0)).sqrt()
    };
    let sym_blocks = sym_n.max(1);
    match metric {
        MetricId::ExpMinusClb => {
            if ec_n == 0 {
                f64::INFINITY
            } else {
                let blocks = if u.ec_block_count > 0 {
                    u.ec_block_count
                } else {
                    (ec_n / crate::bayes_worker::dup_deal_len_for_players(players)).max(1)
                };
                empirical_bayes_block_se(u.ec_gap_se, blocks, 0.42, 0.015)
            }
        }
        MetricId::ClbMinusPol => {
            if cp_n == 0 {
                f64::INFINITY
            } else {
                let blocks = if u.cp_block_count > 0 {
                    u.cp_block_count
                } else {
                    (cp_n / crate::bayes_worker::dup_deal_len_for_players(players)).max(1)
                };
                empirical_bayes_block_se(u.cp_gap_se, blocks, 0.36, 0.015)
            }
        }
        // Conjugate Empirical-Bayes SE shrinkage (`nu0 = 3`) on all continuous `Sym` metrics so
        // `N = 3` (`df = 2`) micro-scouts never collapse to near-zero sample SE!
        MetricId::Kl => empirical_bayes_block_se(u.kl_se, sym_blocks, 0.08, 0.004),
        MetricId::QSpread => empirical_bayes_block_se(u.q_spread_se, sym_blocks, 0.035, 0.002),
        MetricId::Turns => empirical_bayes_block_se(u.turns_se, sym_blocks, 10.0, 0.25),
        MetricId::P95 => {
            // At `N < 10`, empirical `p95` is a small-sample order statistic (`max_3` at `N=3`), so
            // widen SE to prevent optimistic small-N p95 scouts from overpowering the surrogate.
            let base = empirical_bayes_block_se(u.turns_se, sym_blocks, 10.0, 0.25) * 2.1;
            if sym_n < 10 { base * 1.6 } else { base }
        }
        MetricId::Cv => 0.14 / sqrt_n,
        MetricId::SdPlusDraw => {
            let sd_or_draw = u
                .sd_or_draw_count
                .unwrap_or_else(|| u.sd_count.saturating_add(u.draw_count));
            beta_se(u64::from(sd_or_draw), sym_n.max(1) as u64)
        }
        MetricId::LateLc => empirical_bayes_block_se(u.late_lc_se, sym_blocks, 2.1, 0.05),
        MetricId::Close2nd => empirical_bayes_block_se(u.close_2nd_se, sym_blocks, 0.24, 0.01),
        MetricId::MidLift => 0.65 / sqrt_n,
        MetricId::RuMargin => empirical_bayes_block_se(u.ru_margin_se, sym_blocks, 0.14, 0.008),
        // Turn-level proportions have within-game correlation (~1.8x effective design effect).
        MetricId::UnclampLoss => beta_se(u.unclamp_tot, u.pturn_tot.max(1)) * 1.8,
        MetricId::ScoringRate => beta_se(u.scoring_turn_tot, u.pturn_tot.max(1)) * 1.8,
        MetricId::SeatSkewExcess => {
            let fair = 1.0 / (players as f64);
            ((fair * (1.0 - fair)) / n).sqrt() * 0.85
        }
        MetricId::MinHp => 0.18 / sqrt_n,
        MetricId::MaxFizzle => {
            if u.max_fizzle_den >= 10 {
                beta_se(u.max_fizzle_num, u.max_fizzle_den)
            } else {
                // `max_fizzle` is censored to 0.0 when no power reached 10 activations (e.g. N=3 scouts):
                // treat as unobserved (`INFINITY`) so synthetic zeroes never poison the fizzle surrogate!
                f64::INFINITY
            }
        }
        MetricId::BtSpread => 1.1 / sqrt_n,
        MetricId::VoidLive => beta_se(u.vvl_tot, u.mv_tot.max(1)) * 100.0 * 1.6,
        MetricId::Ded => beta_se(u.ded_tot, u.mv_tot.max(1)) * 100.0 * 1.6,
        MetricId::DeadEnds => empirical_bayes_block_se(u.dead_ends_se, sym_blocks, 1.5, 0.04),
        MetricId::Voids => empirical_bayes_block_se(u.voids_se, sym_blocks, 1.6, 0.04),
    }
}

#[must_use]
pub fn sampling_se_for_metric(
    idx: usize,
    u: &crate::bayes_worker::CellUncertaintySummary,
    players: usize,
) -> f64 {
    MetricId::from_index(idx).map_or(f64::INFINITY, |m| sampling_se_for_metric_id(m, u, players))
}

#[inline]
fn band(x: f64, lo: f64, hi: f64, falloff: f64) -> f64 {
    if x >= lo && x <= hi {
        return 1.0;
    }
    let d = if x < lo { lo - x } else { x - hi };
    (1.0 - d / falloff.max(1e-6)).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy)]
pub struct AiCellScore {
    pub pm: f64,
    pub sk: f64,
    pub pc: f64,
    pub ar: f64,
    pub fr: f64,
    pub ok: bool,
}

#[must_use]
pub fn score_cell_ai(raw_m: &[f64; NUM_METRICS], players: usize) -> AiCellScore {
    let m = MetricVec(*raw_m);
    // Calibrated Mix/2P spans accounting for 3P-6P cross-tier rank amplification `(1 + c_p/2)`
    // so 5P/6P skill separation retains real dynamic range instead of prematurely saturating at 1.0.
    let (ec_span, cp_span) = match players {
        2 => (0.42f64, 0.48f64),
        3 => (0.48, 0.54),
        4 => (0.44, 0.50),
        5 => (0.48, 0.52),
        _ => (0.42, 0.46),
    };
    let s_ec = ((m[MetricId::ExpMinusClb] - 0.08) / ec_span).clamp(0.0, 1.0);
    let s_cp = ((m[MetricId::ClbMinusPol] - 0.12) / cp_span).clamp(0.0, 1.0);
    let s_kl = band(m[MetricId::Kl], 0.08, 0.55, 0.15);
    // Avoid punishing strong tactical Q-spread with a narrow upper cliff: full score over [0.025, 0.35],
    // gentle falloff only for pathological runaway Q-spread (> 0.35).
    let qs_scaled = m[MetricId::QSpread] * (players as f64) * 0.5;
    let s_qs = if qs_scaled < 0.025 {
        (qs_scaled / 0.025).clamp(0.0, 1.0)
    } else if qs_scaled <= 0.35 {
        1.0
    } else {
        (1.0 - (qs_scaled - 0.35) / 0.30).clamp(0.0, 1.0)
    };
    let sk = (s_ec * 35.0 + s_cp * 25.0 + s_kl * 20.0 + s_qs * 20.0).clamp(0.0, 100.0);

    let rpp = m[MetricId::Turns] / (players as f64);
    let (rpp_lo, rpp_hi) = match players {
        2 => (14.0, 24.0),
        3 => (11.0, 18.0),
        4 => (9.0, 15.0),
        5 => (7.5, 13.0),
        _ => (6.5, 11.0),
    };
    let s_tot_t = band(m[MetricId::Turns], 34.0, 58.0, 24.0);
    let s_rpp = band(rpp, rpp_lo, rpp_hi, 6.0);
    let p95_knee = 72.0 + 5.0 * (players.saturating_sub(4) as f64);
    let s_p95 = (1.0 - (m[MetricId::P95] - p95_knee).max(0.0) / 40.0).clamp(0.0, 1.0);
    let s_cv = (1.0 - (m[MetricId::Cv] - 0.32).max(0.0) / 0.3).clamp(0.0, 1.0);
    let s_clean = (1.0 - (m[MetricId::SdPlusDraw] - 0.05).max(0.0) / 0.25).clamp(0.0, 1.0);
    let pc = (s_tot_t * 24.0 + s_rpp * 20.0 + s_p95 * 16.0 + s_cv * 12.0 + s_clean * 28.0)
        .clamp(0.0, 100.0);

    let s_late = band(m[MetricId::LateLc], 1.2, 5.5, 2.0);
    let s_close = band(m[MetricId::Close2nd], 0.3, 0.85, 0.25);
    // Player-count-normalized midpoint lift in [0, 1] (`0` = coinflip, `1` = 100% snowball):
    // rewards healthy mid-game progress (`0.25..0.65`) while penalizing both coinflips and runaway snowballs!
    let norm_mid = (m[MetricId::MidLift] - 1.0) / ((players as f64) - 1.0).max(1.0);
    let s_mid = band(norm_mid, 0.25, 0.65, 0.30);
    // Player-count-normalized runner-up margin knee: `second_s` is the maximum of `(N - 1)`
    // chasers, so 2P (1 chaser) naturally has a wider expected gap than 6P (5 chasers).
    let ru_knee = match players {
        2 => 0.36,
        3 => 0.30,
        4 => 0.26,
        5 => 0.24,
        _ => 0.22,
    };
    let s_ru = (1.0 - (m[MetricId::RuMargin] - ru_knee).max(0.0) / 0.3).clamp(0.0, 1.0);
    let s_loss = (1.0 - (m[MetricId::UnclampLoss] - 0.32).max(0.0) / 0.35).clamp(0.0, 1.0);
    let s_score_rate = ((m[MetricId::ScoringRate] - 0.35) / 0.30).clamp(0.0, 1.0);
    let ar = (s_late * 22.0
        + s_close * 20.0
        + s_mid * 18.0
        + s_ru * 15.0
        + s_loss * 15.0
        + s_score_rate * 10.0)
        .clamp(0.0, 100.0);

    let s_seat = (1.0 - (m[MetricId::SeatSkewExcess] - 0.04).max(0.0) / 0.16).clamp(0.0, 1.0);
    let s_hp = ((m[MetricId::MinHp] - 0.18) / 0.18).clamp(0.0, 1.0);
    let s_fz = (1.0 - (m[MetricId::MaxFizzle] - 0.02).max(0.0) / 0.1).clamp(0.0, 1.0);
    let s_bt = (1.0 - (m[MetricId::BtSpread] - 1.5).max(0.0) / 2.5).clamp(0.0, 1.0);
    let fr = (s_seat * 30.0 + s_hp * 25.0 + s_fz * 25.0 + s_bt * 20.0).clamp(0.0, 100.0);

    let p95_gate = 108.0 + 4.0 * (players.saturating_sub(4) as f64);
    let rpp_gate = match players {
        2 => 10.0,
        3 => 8.0,
        4 => 6.5,
        5 => 5.5,
        _ => 4.8,
    };
    let ok = m[MetricId::SdPlusDraw] <= 0.2
        && m[MetricId::VoidLive] <= 3.5
        && m[MetricId::Ded] <= 5.0
        && m[MetricId::MaxFizzle] <= 0.1
        && m[MetricId::P95] <= p95_gate
        && rpp >= rpp_gate;

    let pm = 0.3 * sk + 0.3 * pc + 0.25 * ar + 0.15 * fr;
    AiCellScore {
        pm,
        sk,
        pc,
        ar,
        fr,
        ok,
    }
}

pub struct Mulberry32 {
    state: u32,
}

impl Mulberry32 {
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    #[must_use]
    pub fn next_f64(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = (self.state ^ (self.state >> 15)).wrapping_mul(1 | self.state);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(0x3d | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

pub struct NormalSampler {
    rng: Mulberry32,
    spare: Option<f64>,
}

impl NormalSampler {
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self {
            rng: Mulberry32::new(seed),
            spare: None,
        }
    }

    pub fn sample(&mut self) -> f64 {
        if let Some(val) = self.spare.take() {
            return val;
        }
        let u1 = self.rng.next_f64().max(1e-12);
        let u2 = self.rng.next_f64();
        let r = (-2.0 * u1.ln()).sqrt();
        let th = std::f64::consts::TAU * u2;
        self.spare = Some(r * th.sin());
        r * th.cos()
    }
}

#[must_use]
pub fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = q * ((sorted.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi {
        sorted[lo]
    } else {
        sorted[lo] * ((hi as f64) - pos) + sorted[hi] * (pos - (lo as f64))
    }
}

#[must_use]
pub fn compute_hypervolume(points: &[(f64, f64)], ref_x: f64, ref_y: f64) -> f64 {
    let mut valid: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|&(x, y)| x > ref_x && y > ref_y)
        .collect();
    valid.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut hv = 0.0;
    let mut max_y = ref_y;
    for (x, y) in valid {
        if y > max_y {
            hv += (x - ref_x) * (y - max_y);
            max_y = y;
        }
    }
    hv
}

// ================================================================================================
// Wave 1 & Wave 2 Statistical Accelerators:
// 1. Two-Regime Cross-Player-Count Hierarchical Ridge + Exact Algebraic Projection to Per-P
// 2. 5x5 Multi-Output Co-Kriging (Sigma_tau) + Correlated 5-Vector Cholesky Factor
// 3. Sherman-Morrison Rank-1 Precision Inverse Update (D-Optimal Equalization)
// 4. Pooled-Alpha Paired-CRN `pol0` MFMC + CRN Deal-Effect Centering + Margin Co-Kriging
// ================================================================================================

/// One training observation for the pooled two-regime cross-player-count hierarchical ridge.
#[derive(Debug, Clone)]
pub struct PooledObs<'a> {
    pub config_key: &'a str,
    pub base_row: &'a SparseRow,
    pub players: usize,
    pub target: i16,
    pub y: f64,
    pub se: f64,
}

/// Output of the pooled two-regime hierarchical ridge:
/// - `per_p_fits[pi]` (`pi = 0..5` -> `p = 2..6`): exact `dim = base_dim` projections into `LLLab`'s schema
/// - `sigma_tau`: empirical `5x5` cross-player-count residual covariance for exact Co-Kriging
/// - `grand_by_p`: per-player-count observation means
#[derive(Debug, Clone)]
pub struct HierarchicalRidgeResult {
    pub per_p_fits: [RidgeFit; 5],
    pub sigma_tau: [[f64; 5]; 5],
    pub grand_by_p: [f64; 5],
}

#[inline]
fn p_to_idx(p: usize) -> usize {
    p.clamp(2, 6) - 2
}

/// Fits a single pooled Two-Regime Hierarchical Ridge model across all 5 player counts:
/// - Rule main effects (`1..target_start`) get shared + linear `p_tilde` slope + 2P duel offset.
/// - Target basis (`target_start..main_end`: linear `z_p` + bounded RBF knots) gets shared curve
///   plus symmetric per-player-count offsets `delta_{p, k}` for every `p in {2,3,4,5,6}`, allowing
///   each player count to form its own nonlinear target curve while borrowing strength where data is scarce.
///
/// Projects `(beta, cov_beta)` algebraically onto each `p`'s `dim = base_dim` space to `< 1e-11`
/// and estimates the `5x5` cross-player-count residual covariance `Sigma_tau` for Co-Kriging.
/// Pre-packed pooled CSR design matrix shared across all 22+ metrics in `fit_surrogate_stage`
/// so the 300k+ historical WAL rows are expanded and packed into CSR ONCE instead of 24 times.
pub struct PooledDesignMatrix {
    pub csr: CsrMatrix,
    pub d_pool: usize,
    pub base_dim: usize,
    pub main_end: usize,
    pub target_basis_len: usize,
    pub target_start: usize,
    pub col_p_int_base: usize,
    pub col_p_target_base: usize,
    pub col_p_slope_base: usize,
    pub col_duel_base: usize,
    pub players: Vec<usize>,
    pub config_keys: Vec<String>,
}

/// Builds a shared `PooledDesignMatrix` once from `(config_key, base_row, players)` tuples.
#[must_use]
pub fn build_pooled_design_matrix(
    rows: &[(String, SparseRow, usize)],
    spec: &FeaturePlanSpec,
) -> PooledDesignMatrix {
    let base_dim = spec.dim;
    let main_end = spec.main_end.min(base_dim);
    let target_basis_len = usize::from(spec.use_cont_target) + spec.target_rbf_knots.len();
    let target_start = main_end.saturating_sub(target_basis_len).max(1);
    let rule_main_count = target_start.saturating_sub(1);
    let col_p_int_base = base_dim;
    let col_p_target_base = col_p_int_base + 4;
    let col_p_slope_base = col_p_target_base + 5 * target_basis_len;
    let col_duel_base = col_p_slope_base + rule_main_count;
    let d_pool = col_duel_base + rule_main_count;

    let p_int_col = |p: usize| -> Option<usize> {
        match p {
            2 => Some(col_p_int_base),
            3 => Some(col_p_int_base + 1),
            5 => Some(col_p_int_base + 2),
            6 => Some(col_p_int_base + 3),
            _ => None,
        }
    };

    let n = rows.len();
    let mut offsets: Vec<usize> = Vec::with_capacity(n + 1);
    let mut idx_buf: Vec<u16> = Vec::with_capacity(n * 24);
    let mut val_buf: Vec<f64> = Vec::with_capacity(n * 24);
    let mut players: Vec<usize> = Vec::with_capacity(n);
    let mut config_keys: Vec<String> = Vec::with_capacity(n);
    offsets.push(0);

    for (cfg_key, base_row, p_raw) in rows {
        let p = (*p_raw).clamp(2, 6);
        let pi = p - 2;
        let p_tilde = ((p as f64) - 4.0) * 0.5;
        let is_duel = p == 2;
        players.push(p);
        config_keys.push(cfg_key.clone());

        idx_buf.extend_from_slice(&base_row.idx);
        val_buf.extend_from_slice(&base_row.val);
        if let Some(ic) = p_int_col(p) {
            idx_buf.push(ic as u16);
            val_buf.push(1.0);
        }
        if target_basis_len > 0 {
            let p_t_off = col_p_target_base + pi * target_basis_len;
            for (&bi, &bv) in base_row.idx.iter().zip(base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= target_start && j < main_end {
                    idx_buf.push((p_t_off + (j - target_start)) as u16);
                    val_buf.push(bv);
                }
            }
        }
        if p_tilde.abs() > 1e-9 {
            for (&bi, &bv) in base_row.idx.iter().zip(base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= 1 && j < target_start {
                    idx_buf.push((col_p_slope_base + (j - 1)) as u16);
                    val_buf.push(bv * p_tilde);
                }
            }
        }
        if is_duel {
            for (&bi, &bv) in base_row.idx.iter().zip(base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= 1 && j < target_start {
                    idx_buf.push((col_duel_base + (j - 1)) as u16);
                    val_buf.push(bv);
                }
            }
        }
        offsets.push(idx_buf.len());
    }

    PooledDesignMatrix {
        csr: CsrMatrix {
            offsets,
            idx_buf,
            val_buf,
            n_rows: n,
            dim: d_pool,
        },
        d_pool,
        base_dim,
        main_end,
        target_basis_len,
        target_start,
        col_p_int_base,
        col_p_target_base,
        col_p_slope_base,
        col_duel_base,
        players,
        config_keys,
    }
}

/// Fits a hierarchical pooled ridge model reusing a pre-built `PooledDesignMatrix` (bit-identical
/// to `fit_hierarchical_ridge_and_project`, with zero per-metric CSR allocations!).
#[must_use]
pub fn fit_hierarchical_ridge_from_design(
    design: &PooledDesignMatrix,
    row_indices: &[usize],
    ys: &[f64],
    ses: &[f64],
    spec: &FeaturePlanSpec,
    base_prior_sd: f64,
    metric_default: f64,
) -> HierarchicalRidgeResult {
    let base_dim = design.base_dim;
    let main_end = design.main_end;
    let target_basis_len = design.target_basis_len;
    let target_start = design.target_start;
    let col_p_int_base = design.col_p_int_base;
    let col_p_target_base = design.col_p_target_base;
    let col_p_slope_base = design.col_p_slope_base;
    let col_duel_base = design.col_duel_base;
    let d_pool = design.d_pool;
    let base_tau2 = base_prior_sd * base_prior_sd;

    let mut grand_sum = [0.0f64; 5];
    let mut grand_cnt = [0usize; 5];
    let mut valid_idx: Vec<usize> = Vec::with_capacity(row_indices.len());
    let mut valid_y: Vec<f64> = Vec::with_capacity(row_indices.len());
    let mut valid_se: Vec<f64> = Vec::with_capacity(row_indices.len());
    for ((&ri, &y), &se) in row_indices.iter().zip(ys.iter()).zip(ses.iter()) {
        if y.is_finite() && se.is_finite() && se > 0.0 {
            let pi = p_to_idx(design.players[ri]);
            grand_sum[pi] += y;
            grand_cnt[pi] += 1;
            valid_idx.push(ri);
            valid_y.push(y);
            valid_se.push(se);
        }
    }
    let n = valid_idx.len();
    let all_mean = if n == 0 {
        metric_default
    } else {
        valid_y.iter().sum::<f64>() / (n as f64)
    };
    let mut grand_by_p = [all_mean; 5];
    for pi in 0..5 {
        if grand_cnt[pi] > 0 {
            grand_by_p[pi] = grand_sum[pi] / (grand_cnt[pi] as f64);
        }
    }

    if n < 8 {
        let mut fits_vec = Vec::with_capacity(5);
        let mut sigma_tau = [[0.0f64; 5]; 5];
        for pi in 0..5 {
            let mut beta = vec![0.0f64; base_dim];
            beta[0] = grand_by_p[pi];
            let mut cov_beta = vec![0.0f64; base_dim * base_dim];
            for j in 0..base_dim {
                cov_beta[j * base_dim + j] = if j == 0 { base_tau2 } else { base_tau2 * 0.25 };
            }
            fits_vec.push(RidgeFit {
                beta,
                cov_beta,
                tau2: base_tau2,
                dim: base_dim,
                n_obs: grand_cnt[pi],
            });
            sigma_tau[pi][pi] = base_tau2;
        }
        let per_p_fits: [RidgeFit; 5] = fits_vec.try_into().expect("5 player counts");
        return HierarchicalRidgeResult {
            per_p_fits,
            sigma_tau,
            grand_by_p,
        };
    }

    let p_int_col = |p: usize| -> Option<usize> {
        match p {
            2 => Some(col_p_int_base),
            3 => Some(col_p_int_base + 1),
            5 => Some(col_p_int_base + 2),
            6 => Some(col_p_int_base + 3),
            _ => None,
        }
    };

    let csr = &design.csr;
    let mut tau2 = base_tau2;
    let mut beta = vec![0.0f64; d_pool];
    let mut cov_beta = vec![0.0f64; d_pool * d_pool];
    let mut loo_resids: Vec<f64> = vec![0.0f64; n];

    for pass in 0..2 {
        let mut xtwx = vec![0.0f64; d_pool * d_pool];
        let mut xtwy = vec![0.0f64; d_pool];
        for k in 0..n {
            let ri = valid_idx[k];
            let se = valid_se[k];
            let w = 1.0 / (se * se + tau2);
            let y = valid_y[k];
            let start = csr.offsets[ri];
            let end = csr.offsets[ri + 1];
            for a in start..end {
                let ia = usize::from(csr.idx_buf[a]);
                let wva = w * csr.val_buf[a];
                xtwy[ia] += wva * y;
                let row_base = ia * d_pool;
                xtwx[row_base + ia] += wva * csr.val_buf[a];
                for b in (a + 1)..end {
                    let ib = usize::from(csr.idx_buf[b]);
                    xtwx[row_base + ib] += wva * csr.val_buf[b];
                }
            }
        }
        for a in 0..d_pool {
            for b in 0..a {
                xtwx[a * d_pool + b] = xtwx[b * d_pool + a];
            }
            let lam = if a == 0 {
                1e-4
            } else if a < main_end {
                1.5 / base_tau2
            } else if a < base_dim {
                6.0 / base_tau2
            } else if a < col_p_target_base {
                0.4 / base_tau2
            } else if a < col_p_slope_base {
                let rel_k = (a - col_p_target_base) % target_basis_len.max(1);
                if spec.use_cont_target && rel_k == 0 {
                    1.5 / base_tau2
                } else {
                    0.8 / base_tau2
                }
            } else {
                3.5 / base_tau2
            };
            xtwx[a * d_pool + a] += lam;
        }
        cov_beta = cholesky_invert(&xtwx, d_pool);
        beta = vec![0.0f64; d_pool];
        for (a, slot) in beta.iter_mut().enumerate().take(d_pool) {
            let mut s = 0.0;
            let base = a * d_pool;
            for b in 0..d_pool {
                s += cov_beta[base + b] * xtwy[b];
            }
            *slot = s;
        }

        if n >= 12 {
            let mut loo_var_sum = 0.0;
            let mut se2_sum = 0.0;
            for k in 0..n {
                let ri = valid_idx[k];
                let start = csr.offsets[ri];
                let end = csr.offsets[ri + 1];
                let mut pred = 0.0;
                let mut qf = 0.0;
                for a in start..end {
                    let ia = usize::from(csr.idx_buf[a]);
                    let va = csr.val_buf[a];
                    pred += va * beta[ia];
                    let base = ia * d_pool;
                    qf += va * va * cov_beta[base + ia];
                    for b in (a + 1)..end {
                        qf += 2.0
                            * va
                            * csr.val_buf[b]
                            * cov_beta[base + usize::from(csr.idx_buf[b])];
                    }
                }
                let r = valid_y[k] - pred;
                let se = valid_se[k];
                let w = 1.0 / (se * se + tau2);
                let hii = (w * qf.max(0.0)).min(0.85);
                let inv_1mh = 1.0 / (1.0 - hii).max(0.15);
                loo_resids[k] = r * inv_1mh.sqrt();
                loo_var_sum += (r * r) * inv_1mh;
                se2_sum += se * se;
            }
            if pass == 0 {
                let raw_var = loo_var_sum / (n as f64) - se2_sum / (n as f64);
                tau2 = raw_var.clamp((base_tau2 * 0.05).max(1e-6), base_tau2 * 4.0);
            }
        }
    }

    let sigma_tau = estimate_cross_p_residual_cov_indexed(
        &valid_idx,
        &valid_se,
        &design.players,
        &design.config_keys,
        &loo_resids,
        tau2,
        base_tau2,
    );

    let mut fits_vec: Vec<RidgeFit> = Vec::with_capacity(5);
    for (pi, &p) in PLAYERS.iter().enumerate() {
        let p_tilde = ((p as f64) - 4.0) * 0.5;
        let is_duel = p == 2;
        let mut col_terms: Vec<[(usize, f64); 3]> = vec![[(0, 0.0); 3]; base_dim];
        let mut col_len: Vec<usize> = vec![0usize; base_dim];

        for j in 0..base_dim {
            let mut k = 0usize;
            col_terms[j][k] = (j, 1.0);
            k += 1;
            if j == 0 {
                if let Some(ic) = p_int_col(p) {
                    col_terms[j][k] = (ic, 1.0);
                    k += 1;
                }
            } else if j < target_start {
                if p_tilde.abs() > 1e-9 {
                    col_terms[j][k] = (col_p_slope_base + (j - 1), p_tilde);
                    k += 1;
                }
                if is_duel {
                    col_terms[j][k] = (col_duel_base + (j - 1), 1.0);
                    k += 1;
                }
            } else if j < main_end {
                let p_t_col = col_p_target_base + pi * target_basis_len + (j - target_start);
                col_terms[j][k] = (p_t_col, 1.0);
                k += 1;
            }
            col_len[j] = k;
        }

        let mut beta_p = vec![0.0f64; base_dim];
        for j in 0..base_dim {
            let mut s = 0.0;
            for &(r, w) in &col_terms[j][..col_len[j]] {
                s += w * beta[r];
            }
            beta_p[j] = s;
        }

        let mut cov_p = vec![0.0f64; base_dim * base_dim];
        for j in 0..base_dim {
            let tj = &col_terms[j][..col_len[j]];
            for k in j..base_dim {
                let tk = &col_terms[k][..col_len[k]];
                let mut s = 0.0;
                for &(r, wr) in tj {
                    let row_base = r * d_pool;
                    for &(c, wc) in tk {
                        s += wr * wc * cov_beta[row_base + c];
                    }
                }
                cov_p[j * base_dim + k] = s;
                cov_p[k * base_dim + j] = s;
            }
        }

        fits_vec.push(RidgeFit {
            beta: beta_p,
            cov_beta: cov_p,
            tau2: sigma_tau[pi][pi].max(1e-8),
            dim: base_dim,
            n_obs: n,
        });
    }

    let per_p_fits: [RidgeFit; 5] = fits_vec.try_into().expect("5 player counts");
    HierarchicalRidgeResult {
        per_p_fits,
        sigma_tau,
        grand_by_p,
    }
}

fn estimate_cross_p_residual_cov_indexed(
    valid_idx: &[usize],
    valid_se: &[f64],
    players: &[usize],
    config_keys: &[String],
    loo_resids: &[f64],
    pooled_tau2: f64,
    base_tau2: f64,
) -> [[f64; 5]; 5] {
    let mut diag_ss = [0.0f64; 5];
    let mut diag_se2 = [0.0f64; 5];
    let mut diag_cnt = [0usize; 5];
    let mut by_cfg: HashMap<&str, [(f64, usize); 5]> = HashMap::new();

    for (k, &ri) in valid_idx.iter().enumerate() {
        let pi = p_to_idx(players[ri]);
        let r = loo_resids[k];
        let se = valid_se[k];
        diag_ss[pi] += r * r;
        diag_se2[pi] += se * se;
        diag_cnt[pi] += 1;
        let entry = by_cfg.entry(config_keys[ri].as_str()).or_insert([(0.0, 0); 5]);
        entry[pi].0 += r;
        entry[pi].1 += 1;
    }

    let mut diag_var = [pooled_tau2; 5];
    for pi in 0..5 {
        if diag_cnt[pi] >= 8 {
            let n = diag_cnt[pi] as f64;
            let raw = (diag_ss[pi] - diag_se2[pi]) / n;
            let shrink = n / (n + 12.0);
            diag_var[pi] = (shrink * raw + (1.0 - shrink) * pooled_tau2)
                .clamp(base_tau2 * 0.20, base_tau2 * 4.0);
        }
    }

    let mut pair_prod = [[0.0f64; 5]; 5];
    let mut pair_cnt = [[0usize; 5]; 5];
    for res in by_cfg.values() {
        for a in 0..5 {
            if res[a].1 == 0 {
                continue;
            }
            let ra = res[a].0 / (res[a].1 as f64);
            for b in (a + 1)..5 {
                if res[b].1 == 0 {
                    continue;
                }
                let rb = res[b].0 / (res[b].1 as f64);
                pair_prod[a][b] += ra * rb;
                pair_cnt[a][b] += 1;
            }
        }
    }

    let mut sigma = [[0.0f64; 5]; 5];
    for a in 0..5 {
        sigma[a][a] = diag_var[a];
        for b in (a + 1)..5 {
            let c = pair_cnt[a][b];
            if c >= 4 {
                let cov_raw = pair_prod[a][b] / (c as f64);
                let denom = (diag_var[a] * diag_var[b]).sqrt().max(1e-9);
                let r_raw = (cov_raw / denom).clamp(-0.92, 0.92);
                let shrink = (c as f64) / ((c as f64) + 15.0);
                let r = (shrink * r_raw).clamp(-0.88, 0.88);
                let cov_ab = r * denom;
                sigma[a][b] = cov_ab;
                sigma[b][a] = cov_ab;
            }
        }
    }

    for _ in 0..6 {
        if try_cholesky_5x5(&sigma).is_some() {
            return sigma;
        }
        for (a, row) in sigma.iter_mut().enumerate() {
            for (b, val) in row.iter_mut().enumerate() {
                if a != b {
                    *val *= 0.75;
                }
            }
        }
    }
    let mut fallback = [[0.0f64; 5]; 5];
    for a in 0..5 {
        fallback[a][a] = diag_var[a];
    }
    fallback
}

#[must_use]
pub fn fit_hierarchical_ridge_and_project(
    obs: &[PooledObs<'_>],
    spec: &FeaturePlanSpec,
    base_prior_sd: f64,
    metric_default: f64,
) -> HierarchicalRidgeResult {
    let base_dim = spec.dim;
    let main_end = spec.main_end.min(base_dim);
    let target_basis_len = usize::from(spec.use_cont_target) + spec.target_rbf_knots.len();
    let target_start = main_end.saturating_sub(target_basis_len).max(1);
    let rule_main_count = target_start.saturating_sub(1);
    let base_tau2 = base_prior_sd * base_prior_sd;

    // Pooled column layout:
    //   [0 .. base_dim)                                       : shared base features (intercept, rule mains, target basis, interactions)
    //   [base_dim .. base_dim + 4)                            : player intercepts for p in {2, 3, 5, 6} (p=4 baseline)
    //   [col_p_target_base .. + 5 * target_basis_len)         : symmetric per-p target basis offsets (p=2..=6)
    //   [col_p_slope_base .. + rule_main_count)               : linear p-slope * rule main effects ((p - 4) / 2)
    //   [col_duel_base .. + rule_main_count)                  : explicit 2P duel offset * rule main effects (I[p == 2])
    let col_p_int_base = base_dim;
    let col_p_target_base = col_p_int_base + 4;
    let col_p_slope_base = col_p_target_base + 5 * target_basis_len;
    let col_duel_base = col_p_slope_base + rule_main_count;
    let d_pool = col_duel_base + rule_main_count;

    let mut grand_sum = [0.0f64; 5];
    let mut grand_cnt = [0usize; 5];
    let mut valid_obs: Vec<&PooledObs<'_>> = Vec::with_capacity(obs.len());
    for o in obs {
        if o.y.is_finite() && o.se.is_finite() && o.se > 0.0 {
            let pi = p_to_idx(o.players);
            grand_sum[pi] += o.y;
            grand_cnt[pi] += 1;
            valid_obs.push(o);
        }
    }
    let all_mean = if valid_obs.is_empty() {
        metric_default
    } else {
        valid_obs.iter().map(|o| o.y).sum::<f64>() / (valid_obs.len() as f64)
    };
    let mut grand_by_p = [all_mean; 5];
    for pi in 0..5 {
        if grand_cnt[pi] > 0 {
            grand_by_p[pi] = grand_sum[pi] / (grand_cnt[pi] as f64);
        }
    }

    if valid_obs.len() < 8 {
        let mut fits_vec = Vec::with_capacity(5);
        let mut sigma_tau = [[0.0f64; 5]; 5];
        for pi in 0..5 {
            let mut beta = vec![0.0f64; base_dim];
            beta[0] = grand_by_p[pi];
            let mut cov_beta = vec![0.0f64; base_dim * base_dim];
            for j in 0..base_dim {
                cov_beta[j * base_dim + j] = if j == 0 { base_tau2 } else { base_tau2 * 0.25 };
            }
            fits_vec.push(RidgeFit {
                beta,
                cov_beta,
                tau2: base_tau2,
                dim: base_dim,
                n_obs: grand_cnt[pi],
            });
            sigma_tau[pi][pi] = base_tau2;
        }
        let per_p_fits: [RidgeFit; 5] = fits_vec.try_into().expect("5 player counts");
        return HierarchicalRidgeResult {
            per_p_fits,
            sigma_tau,
            grand_by_p,
        };
    }

    let p_int_col = |p: usize| -> Option<usize> {
        match p {
            2 => Some(col_p_int_base),
            3 => Some(col_p_int_base + 1),
            5 => Some(col_p_int_base + 2),
            6 => Some(col_p_int_base + 3),
            _ => None,
        }
    };

    let mut pooled_rows: Vec<SparseRow> = Vec::with_capacity(valid_obs.len());
    let mut ys: Vec<f64> = Vec::with_capacity(valid_obs.len());
    let mut ses: Vec<f64> = Vec::with_capacity(valid_obs.len());
    for o in &valid_obs {
        let p = o.players.clamp(2, 6);
        let pi = p - 2;
        let p_tilde = ((p as f64) - 4.0) * 0.5;
        let is_duel = p == 2;

        let mut idx = Vec::with_capacity(o.base_row.idx.len() + 16);
        let mut val = Vec::with_capacity(o.base_row.val.len() + 16);
        idx.extend_from_slice(&o.base_row.idx);
        val.extend_from_slice(&o.base_row.val);

        if let Some(ic) = p_int_col(p) {
            idx.push(ic as u16);
            val.push(1.0);
        }
        if target_basis_len > 0 {
            let p_t_off = col_p_target_base + pi * target_basis_len;
            for (&bi, &bv) in o.base_row.idx.iter().zip(o.base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= target_start && j < main_end {
                    idx.push((p_t_off + (j - target_start)) as u16);
                    val.push(bv);
                }
            }
        }
        if p_tilde.abs() > 1e-9 {
            for (&bi, &bv) in o.base_row.idx.iter().zip(o.base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= 1 && j < target_start {
                    idx.push((col_p_slope_base + (j - 1)) as u16);
                    val.push(bv * p_tilde);
                }
            }
        }
        if is_duel {
            for (&bi, &bv) in o.base_row.idx.iter().zip(o.base_row.val.iter()) {
                let j = usize::from(bi);
                if j >= 1 && j < target_start {
                    idx.push((col_duel_base + (j - 1)) as u16);
                    val.push(bv);
                }
            }
        }
        pooled_rows.push(SparseRow { idx, val });
        ys.push(o.y);
        ses.push(o.se);
    }

    let row_refs: Vec<&SparseRow> = pooled_rows.iter().collect();
    let csr = pack_csr_matrix(&row_refs, d_pool);

    let n = csr.n_rows;
    let mut tau2 = base_tau2;
    let mut beta = vec![0.0f64; d_pool];
    let mut cov_beta = vec![0.0f64; d_pool * d_pool];
    let mut loo_resids: Vec<f64> = vec![0.0f64; n];

    for pass in 0..2 {
        let mut xtwx = vec![0.0f64; d_pool * d_pool];
        let mut xtwy = vec![0.0f64; d_pool];
        for i in 0..n {
            let se = ses[i];
            let w = 1.0 / (se * se + tau2);
            let y = ys[i];
            let start = csr.offsets[i];
            let end = csr.offsets[i + 1];
            for a in start..end {
                let ia = usize::from(csr.idx_buf[a]);
                let wva = w * csr.val_buf[a];
                xtwy[ia] += wva * y;
                let row_base = ia * d_pool;
                xtwx[row_base + ia] += wva * csr.val_buf[a];
                for b in (a + 1)..end {
                    let ib = usize::from(csr.idx_buf[b]);
                    xtwx[row_base + ib] += wva * csr.val_buf[b];
                }
            }
        }
        for a in 0..d_pool {
            for b in 0..a {
                xtwx[a * d_pool + b] = xtwx[b * d_pool + a];
            }
            let lam = if a == 0 {
                1e-4
            } else if a < main_end {
                1.5 / base_tau2
            } else if a < base_dim {
                6.0 / base_tau2
            } else if a < col_p_target_base {
                0.4 / base_tau2
            } else if a < col_p_slope_base {
                // Per-P target basis offsets: keep RBF knots slightly looser than linear `z_p`
                // so per-P interior peaks bend cleanly without linear extrapolation into boundaries!
                let rel_k = (a - col_p_target_base) % target_basis_len.max(1);
                if spec.use_cont_target && rel_k == 0 {
                    1.5 / base_tau2
                } else {
                    0.8 / base_tau2
                }
            } else {
                3.5 / base_tau2
            };
            xtwx[a * d_pool + a] += lam;
        }
        cov_beta = cholesky_invert(&xtwx, d_pool);
        beta = vec![0.0f64; d_pool];
        for (a, slot) in beta.iter_mut().enumerate().take(d_pool) {
            let mut s = 0.0;
            let base = a * d_pool;
            for b in 0..d_pool {
                s += cov_beta[base + b] * xtwy[b];
            }
            *slot = s;
        }

        if n >= 12 {
            let mut loo_var_sum = 0.0;
            let mut se2_sum = 0.0;
            for i in 0..n {
                let start = csr.offsets[i];
                let end = csr.offsets[i + 1];
                let mut pred = 0.0;
                let mut qf = 0.0;
                for a in start..end {
                    let ia = usize::from(csr.idx_buf[a]);
                    let va = csr.val_buf[a];
                    pred += va * beta[ia];
                    let base = ia * d_pool;
                    qf += va * va * cov_beta[base + ia];
                    for b in (a + 1)..end {
                        qf += 2.0
                            * va
                            * csr.val_buf[b]
                            * cov_beta[base + usize::from(csr.idx_buf[b])];
                    }
                }
                let r = ys[i] - pred;
                let se = ses[i];
                let w = 1.0 / (se * se + tau2);
                let hii = (w * qf.max(0.0)).min(0.85);
                let inv_1mh = 1.0 / (1.0 - hii).max(0.15);
                // Store `r / sqrt(1 - h_ii)` so `r_adj^2 = r^2 / (1 - h_ii)` is unbiased for `tau^2 + se^2`!
                loo_resids[i] = r * inv_1mh.sqrt();
                loo_var_sum += (r * r) * inv_1mh;
                se2_sum += se * se;
            }
            if pass == 0 {
                let raw_var = loo_var_sum / (n as f64) - se2_sum / (n as f64);
                tau2 = raw_var.clamp((base_tau2 * 0.05).max(1e-6), base_tau2 * 4.0);
            }
        }
    }

    // Estimate 5x5 empirical cross-player-count residual covariance Sigma_tau from multi-P configs
    let sigma_tau = estimate_cross_p_residual_cov(&valid_obs, &loo_resids, tau2, base_tau2);

    // Project (beta, cov_beta) algebraically onto each player count's `dim = base_dim` schema
    // using the exact sparse linear map `P_p` (at most 3 nonzeros per column!).
    let mut fits_vec: Vec<RidgeFit> = Vec::with_capacity(5);
    for (pi, &p) in PLAYERS.iter().enumerate() {
        let p_tilde = ((p as f64) - 4.0) * 0.5;
        let is_duel = p == 2;
        let mut col_terms: Vec<[(usize, f64); 3]> = vec![[(0, 0.0); 3]; base_dim];
        let mut col_len: Vec<usize> = vec![0usize; base_dim];

        for j in 0..base_dim {
            let mut k = 0usize;
            col_terms[j][k] = (j, 1.0);
            k += 1;
            if j == 0 {
                if let Some(ic) = p_int_col(p) {
                    col_terms[j][k] = (ic, 1.0);
                    k += 1;
                }
            } else if j < target_start {
                if p_tilde.abs() > 1e-9 {
                    col_terms[j][k] = (col_p_slope_base + (j - 1), p_tilde);
                    k += 1;
                }
                if is_duel {
                    col_terms[j][k] = (col_duel_base + (j - 1), 1.0);
                    k += 1;
                }
            } else if j < main_end {
                let p_t_col = col_p_target_base + pi * target_basis_len + (j - target_start);
                col_terms[j][k] = (p_t_col, 1.0);
                k += 1;
            }
            col_len[j] = k;
        }

        let mut beta_p = vec![0.0f64; base_dim];
        for j in 0..base_dim {
            let mut s = 0.0;
            for &(r, w) in &col_terms[j][..col_len[j]] {
                s += w * beta[r];
            }
            beta_p[j] = s;
        }

        let mut cov_p = vec![0.0f64; base_dim * base_dim];
        for j in 0..base_dim {
            let tj = &col_terms[j][..col_len[j]];
            for k in j..base_dim {
                let tk = &col_terms[k][..col_len[k]];
                let mut s = 0.0;
                for &(r, wr) in tj {
                    let row_base = r * d_pool;
                    for &(c, wc) in tk {
                        s += wr * wc * cov_beta[row_base + c];
                    }
                }
                cov_p[j * base_dim + k] = s;
                cov_p[k * base_dim + j] = s;
            }
        }

        fits_vec.push(RidgeFit {
            beta: beta_p,
            cov_beta: cov_p,
            tau2: sigma_tau[pi][pi].max(1e-8),
            dim: base_dim,
            n_obs: valid_obs.len(),
        });
    }

    let per_p_fits: [RidgeFit; 5] = fits_vec.try_into().expect("5 player counts");
    HierarchicalRidgeResult {
        per_p_fits,
        sigma_tau,
        grand_by_p,
    }
}

/// Estimates the `5x5` cross-player-count residual covariance matrix `Sigma_tau` from configs
/// measured at multiple player counts, shrunk cleanly toward a positive-definite diagonal.
fn estimate_cross_p_residual_cov(
    obs: &[&PooledObs<'_>],
    loo_resids: &[f64],
    pooled_tau2: f64,
    base_tau2: f64,
) -> [[f64; 5]; 5] {
    let mut diag_ss = [0.0f64; 5];
    let mut diag_se2 = [0.0f64; 5];
    let mut diag_cnt = [0usize; 5];
    let mut by_cfg: HashMap<&str, [(f64, usize); 5]> = HashMap::new();

    for (i, o) in obs.iter().enumerate() {
        let pi = p_to_idx(o.players);
        let r = loo_resids[i];
        diag_ss[pi] += r * r;
        diag_se2[pi] += o.se * o.se;
        diag_cnt[pi] += 1;
        let entry = by_cfg.entry(o.config_key).or_insert([(0.0, 0); 5]);
        entry[pi].0 += r;
        entry[pi].1 += 1;
    }

    let mut diag_var = [pooled_tau2; 5];
    for pi in 0..5 {
        if diag_cnt[pi] >= 8 {
            let n = diag_cnt[pi] as f64;
            let raw = (diag_ss[pi] - diag_se2[pi]) / n;
            // Empirical-Bayes shrinkage toward pooled_tau2
            let shrink = n / (n + 12.0);
            diag_var[pi] = (shrink * raw + (1.0 - shrink) * pooled_tau2)
                .clamp(base_tau2 * 0.20, base_tau2 * 4.0);
        }
    }

    let mut pair_prod = [[0.0f64; 5]; 5];
    let mut pair_cnt = [[0usize; 5]; 5];
    for res in by_cfg.values() {
        for a in 0..5 {
            if res[a].1 == 0 {
                continue;
            }
            let ra = res[a].0 / (res[a].1 as f64);
            for b in (a + 1)..5 {
                if res[b].1 == 0 {
                    continue;
                }
                let rb = res[b].0 / (res[b].1 as f64);
                pair_prod[a][b] += ra * rb;
                pair_cnt[a][b] += 1;
            }
        }
    }

    // Build shrunk correlation matrix (shrink off-diagonals toward 0 by n/(n+15) and cap |r|<=0.88)
    let mut sigma = [[0.0f64; 5]; 5];
    for a in 0..5 {
        sigma[a][a] = diag_var[a];
        for b in (a + 1)..5 {
            let c = pair_cnt[a][b];
            if c >= 4 {
                let cov_raw = pair_prod[a][b] / (c as f64);
                let denom = (diag_var[a] * diag_var[b]).sqrt().max(1e-9);
                let r_raw = (cov_raw / denom).clamp(-0.92, 0.92);
                let shrink = (c as f64) / ((c as f64) + 15.0);
                let r = (shrink * r_raw).clamp(-0.88, 0.88);
                let cov_ab = r * denom;
                sigma[a][b] = cov_ab;
                sigma[b][a] = cov_ab;
            }
        }
    }

    // Ensure strict SPD by damping off-diagonals by 0.75 per step (not 0.75^(attempt+1) cumulatively)
    for _ in 0..6 {
        if try_cholesky_5x5(&sigma).is_some() {
            return sigma;
        }
        for (a, row) in sigma.iter_mut().enumerate() {
            for (b, val) in row.iter_mut().enumerate() {
                if a != b {
                    *val *= 0.75;
                }
            }
        }
    }
    let mut fallback = [[0.0f64; 5]; 5];
    for a in 0..5 {
        fallback[a][a] = diag_var[a];
    }
    fallback
}

/// Exact `5x5` lower-triangular Cholesky decomposition returning `None` if not strictly SPD.
#[must_use]
pub fn try_cholesky_5x5(a: &[[f64; 5]; 5]) -> Option<[[f64; 5]; 5]> {
    let mut l = [[0.0f64; 5]; 5];
    for i in 0..5 {
        for j in 0..=i {
            let mut sum = a[i][j];
            for k in 0..j {
                sum -= l[i][k] * l[j][k];
            }
            if i == j {
                if sum <= 1e-12 || !sum.is_finite() {
                    return None;
                }
                l[i][j] = sum.sqrt();
            } else {
                l[i][j] = sum / l[j][j];
            }
        }
    }
    Some(l)
}

/// Exact `5x5` lower-triangular Cholesky factor with diagonal jitter fallback.
#[must_use]
pub fn cholesky_5x5(a: &[[f64; 5]; 5]) -> [[f64; 5]; 5] {
    if let Some(l) = try_cholesky_5x5(a) {
        return l;
    }
    let mut out = [[0.0f64; 5]; 5];
    for i in 0..5 {
        out[i][i] = a[i][i].max(1e-10).sqrt();
    }
    out
}

/// Exact Gaussian `5x5` multi-output Co-Kriging conditioning:
/// Given prior mean `mu[5]`, prior covariance `sigma[5][5]`, and optional per-`p`
/// measurements `obs[5]` with observation variances `obs_var[5]` (`INFINITY` if unmeasured),
/// returns `(post_mean[5], post_cov[5][5])`. Measuring `4P` immediately updates `3P, 5P, 6P`!
#[must_use]
pub fn cokriging_update_5p(
    mu: &[f64; 5],
    sigma: &[[f64; 5]; 5],
    obs: &[Option<f64>; 5],
    obs_var: &[f64; 5],
) -> ([f64; 5], [[f64; 5]; 5]) {
    let mut obs_idx = [0usize; 5];
    let mut m = 0usize;
    for i in 0..5 {
        if obs[i].is_some() && obs_var[i].is_finite() && obs_var[i] > 0.0 {
            obs_idx[m] = i;
            m += 1;
        }
    }
    if m == 0 {
        return (*mu, *sigma);
    }

    // Build m x m innovation covariance S = Sigma_{O,O} + diag(obs_var_O)
    let mut s_mat = vec![0.0f64; m * m];
    let mut resid = [0.0f64; 5];
    for a in 0..m {
        let ia = obs_idx[a];
        resid[a] = obs[ia].unwrap_or(mu[ia]) - mu[ia];
        for b in 0..m {
            let ib = obs_idx[b];
            s_mat[a * m + b] = sigma[ia][ib] + if a == b { obs_var[ia].max(1e-8) } else { 0.0 };
        }
    }
    let s_inv = cholesky_invert(&s_mat, m);

    // K = Sigma_{:,O} * S^{-1} (5 x m)
    let mut k_gain = [[0.0f64; 5]; 5];
    for i in 0..5 {
        for a in 0..m {
            let mut sum = 0.0;
            for b in 0..m {
                sum += sigma[i][obs_idx[b]] * s_inv[b * m + a];
            }
            k_gain[i][a] = sum;
        }
    }

    let mut post_mean = *mu;
    for i in 0..5 {
        let mut delta = 0.0;
        for a in 0..m {
            delta += k_gain[i][a] * resid[a];
        }
        post_mean[i] += delta;
    }

    let mut post_cov = *sigma;
    for i in 0..5 {
        for j in i..5 {
            let mut red = 0.0;
            for a in 0..m {
                red += k_gain[i][a] * sigma[obs_idx[a]][j];
            }
            let v = if i == j {
                (sigma[i][j] - red).max(1e-10)
            } else {
                sigma[i][j] - red
            };
            post_cov[i][j] = v;
            post_cov[j][i] = v;
        }
    }
    (post_mean, post_cov)
}

/// Rank-1 Sherman-Morrison update for intra-batch D-optimal equalization:
/// `Cov <- Cov - (Cov x)(Cov x)^T / (noise_var + x^T Cov x)`
pub fn sherman_morrison_update(cov: &mut [f64], row: &SparseRow, dim: usize, noise_var: f64) {
    let mut cx = vec![0.0f64; dim];
    for (&ci, &v) in row.idx.iter().zip(row.val.iter()) {
        let col = usize::from(ci);
        for i in 0..dim {
            cx[i] += cov[i * dim + col] * v;
        }
    }
    let mut qf = 0.0;
    for (&ci, &v) in row.idx.iter().zip(row.val.iter()) {
        qf += v * cx[usize::from(ci)];
    }
    let denom = noise_var.max(1e-8) + qf.max(0.0);
    if denom <= 1e-12 || !denom.is_finite() {
        return;
    }
    let inv_d = 1.0 / denom;
    for i in 0..dim {
        let cxi = cx[i] * inv_d;
        let base = i * dim;
        for j in i..dim {
            let dec = cxi * cx[j];
            cov[base + j] -= dec;
            if i != j {
                cov[j * dim + i] -= dec;
            }
        }
    }
}

/// Pooled cross-cell CRN deal random effects `delta_{p, d}` (shrunk by Empirical Bayes `n/(n+8)`),
/// plus unbiased pooled-alpha paired-CRN `pol0` MFMC parameters `(alpha, r2)` per `(p, channel)`.
/// Channels: `0 = turns` (metric 4), `1 = sd_plus_draw` (metric 7), `2 = dead_ends` (metric 20), `3 = voids` (metric 21).
#[derive(Debug, Clone)]
pub struct CrnControlVariateStats {
    /// `deal_effect[pi][deal_idx][ch]` = shrunk random effect of deal `deal_idx` vs grand deal mean.
    pub deal_effect: [[[f64; 4]; 24]; 5],
    /// `mfmc_alpha[pi][ch]` = conservative pooled cross-cell OLS slope `Cov(Y_hi, Y_lo) / Var(Y_lo)`.
    pub mfmc_alpha: [[f64; 4]; 5],
    /// `mfmc_r2[pi][ch]` = conservative pooled cross-cell `R^2` (capped at `0.75` for variance safety).
    pub mfmc_r2: [[f64; 4]; 5],
}

impl Default for CrnControlVariateStats {
    fn default() -> Self {
        Self {
            deal_effect: [[[0.0; 4]; 24]; 5],
            mfmc_alpha: [[0.0; 4]; 5],
            mfmc_r2: [[0.0; 4]; 5],
        }
    }
}

#[must_use]
pub fn fit_crn_control_variates(
    cells: &[&crate::bayes_worker::CellOutput],
) -> CrnControlVariateStats {
    let mut out = CrnControlVariateStats::default();

    // 1. Cross-config CRN deal random effects estimated SOLELY from unconditional `pol0_by_deal[0..24]`
    //    (all 24 deals run unconditionally at Phase 1 -> ZERO stopping-time / winner's-curse selection bias!).
    let mut deal_sum = [[[0.0f64; 4]; 24]; 5];
    let mut deal_cnt = [[0usize; 24]; 5];

    // 2. Pooled cross-cell paired (Sym, Pol0) within-cell deviations for zero-bias MFMC slope
    let mut cov_hl = [[0.0f64; 4]; 5];
    let mut var_h = [[0.0f64; 4]; 5];
    let mut var_l = [[0.0f64; 4]; 5];
    let mut pair_n = [[0usize; 4]; 5];

    // 1. Unconditional `sym_by_deal[0..12]` deal random effects (free CRN centering when `pol0` is disabled!)
    let mut sym_deal_sum = [[[0.0f64; 4]; 12]; 5];
    let mut sym_deal_cnt = [[0usize; 12]; 5];

    for c in cells {
        let pi = p_to_idx(c.uncertainty.players);
        let sym_d = &c.uncertainty.sym_by_deal;
        if sym_d.len() >= 12 {
            let mut mean_12 = [0.0f64; 4];
            let mut cnt_12 = 0usize;
            for d in sym_d.iter().take(12).flatten() {
                for ch in 0..4 {
                    mean_12[ch] += f64::from(d[ch]);
                }
                cnt_12 += 1;
            }
            if cnt_12 == 12 {
                let inv = 1.0 / 12.0;
                for m in &mut mean_12 {
                    *m *= inv;
                }
                for (di, d_opt) in sym_d.iter().enumerate().take(12) {
                    if let Some(d) = d_opt {
                        for ch in 0..4 {
                            sym_deal_sum[pi][di][ch] += f64::from(d[ch]) - mean_12[ch];
                        }
                        sym_deal_cnt[pi][di] += 1;
                    }
                }
            }
        }
        let pol_d = &c.uncertainty.pol0_by_deal;
        if pol_d.len() >= 24 {
            let mut mean_c = [0.0f64; 4];
            let mut cnt_c = 0usize;
            for d in pol_d.iter().take(24).flatten() {
                for ch in 0..4 {
                    mean_c[ch] += f64::from(d[ch]);
                }
                cnt_c += 1;
            }
            if cnt_c == 24 {
                let inv = 1.0 / 24.0;
                for m in &mut mean_c {
                    *m *= inv;
                }
                for (di, d_opt) in pol_d.iter().enumerate().take(24) {
                    if let Some(d) = d_opt {
                        for ch in 0..4 {
                            deal_sum[pi][di][ch] += f64::from(d[ch]) - mean_c[ch];
                        }
                        deal_cnt[pi][di] += 1;
                    }
                }
            }
        }

        let shared = sym_d.len().min(pol_d.len());
        if shared >= 4 {
            let mut mh = [0.0f64; 4];
            let mut ml = [0.0f64; 4];
            let mut cnt = 0usize;
            for di in 0..shared {
                if let (Some(sd), Some(pd)) = (sym_d[di], pol_d[di]) {
                    for ch in 0..4 {
                        mh[ch] += f64::from(sd[ch]);
                        ml[ch] += f64::from(pd[ch]);
                    }
                    cnt += 1;
                }
            }
            if cnt >= 4 {
                let inv = 1.0 / (cnt as f64);
                for ch in 0..4 {
                    mh[ch] *= inv;
                    ml[ch] *= inv;
                }
                for di in 0..shared {
                    if let (Some(sd), Some(pd)) = (sym_d[di], pol_d[di]) {
                        for ch in 0..4 {
                            let dh = f64::from(sd[ch]) - mh[ch];
                            let dl = f64::from(pd[ch]) - ml[ch];
                            cov_hl[pi][ch] += dh * dl;
                            var_h[pi][ch] += dh * dh;
                            var_l[pi][ch] += dl * dl;
                            pair_n[pi][ch] += 1;
                        }
                    }
                }
            }
        }
    }

    for pi in 0..5 {
        for ch in 0..4 {
            if pair_n[pi][ch] >= 24 && var_l[pi][ch] > 1e-8 && var_h[pi][ch] > 1e-8 {
                let r = (cov_hl[pi][ch] / (var_h[pi][ch] * var_l[pi][ch]).sqrt()).clamp(0.0, 0.87);
                let shrink = (pair_n[pi][ch] as f64) / ((pair_n[pi][ch] as f64) + 32.0);
                let alpha = shrink * (cov_hl[pi][ch] / var_l[pi][ch]).clamp(0.0, 1.5);
                let r2 = (shrink * r * r).clamp(0.0, 0.72);
                out.mfmc_alpha[pi][ch] = alpha;
                out.mfmc_r2[pi][ch] = r2;
            }
        }
        // Scale unconditional pol0 deal effects by mfmc_alpha when available; otherwise use direct
        // unconditional `sym_by_deal[0..12]` deal random effects (free CRN centering on Sym scouts!).
        for di in 0..24 {
            let n = deal_cnt[pi][di];
            if n >= 6 && (0..4).any(|ch| out.mfmc_alpha[pi][ch] > 0.0) {
                let shrink = (n as f64) / ((n as f64) + 10.0);
                for ch in 0..4 {
                    let pol_eff = shrink * (deal_sum[pi][di][ch] / (n as f64));
                    out.deal_effect[pi][di][ch] = out.mfmc_alpha[pi][ch] * pol_eff;
                }
            } else if di < 12 && sym_deal_cnt[pi][di] >= 12 {
                let sn = sym_deal_cnt[pi][di] as f64;
                let shrink = sn / (sn + 24.0);
                for ch in 0..4 {
                    out.deal_effect[pi][di][ch] = shrink * (sym_deal_sum[pi][di][ch] / sn);
                }
            }
        }
    }
    out
}

/// Applies unbiased Paired-CRN `pol0` MFMC + unconditional deal-effect centering to a cell's
/// `(turns, sd_plus_draw, dead_ends, voids)` observations and returns `(adjusted_val, se_scale)`.
/// IMPORTANT: Caller must keep `adjusted_val` UNCLAMPED into WLS/Co-Kriging (clamping only
/// posterior predictions) to avoid zero-bound clipping bias `E[max(0, Y - C)] > E[Y]`.
/// Channel indices: `0 = turns`, `1 = sd_plus_draw`, `2 = dead_ends`, `3 = voids`.
#[must_use]
pub fn adjust_cell_with_crn_cv(
    raw_val: f64,
    u: &crate::bayes_worker::CellUncertaintySummary,
    cv: &CrnControlVariateStats,
    ch: usize,
) -> (f64, f64) {
    let pi = p_to_idx(u.players);
    // Structurally zero channels (e.g. zero-void rulesets where both Sym and Pol0 are identically 0)
    // should never receive nonzero CV noise!
    if ch != 0
        && raw_val == 0.0
        && u.pol0_means.is_some_and(|pm| pm[ch] == 0.0)
    {
        return (0.0, 1.0);
    }

    let mut val = raw_val;
    let mut var_mult = 1.0f64;

    // 1. Paired-CRN `pol0` MFMC (exact unbiased difference estimator)
    let alpha = cv.mfmc_alpha[pi][ch];
    let r2 = cv.mfmc_r2[pi][ch];
    if alpha > 0.0
        && r2 > 0.02
        && let Some(pol_means) = u.pol0_means
        && u.pol0_games > u.sym_games
        && u.sym_games >= 4
    {
        let shared = u.sym_by_deal.len().min(u.pol0_by_deal.len());
        if shared >= 4 {
            let mut sum_lo_shared = 0.0;
            let mut cnt = 0usize;
            for di in 0..shared {
                if let (Some(_), Some(pd)) = (u.sym_by_deal[di], u.pol0_by_deal[di]) {
                    sum_lo_shared += f64::from(pd[ch]);
                    cnt += 1;
                }
            }
            if cnt >= 4 {
                let mean_lo_shared = sum_lo_shared / (cnt as f64);
                let frac_paired = (cnt as f64) / (u.sym_games.max(cnt) as f64);
                val -= frac_paired * alpha * (mean_lo_shared - pol_means[ch]);
                let extra_frac = ((u.pol0_games - cnt) as f64) / (u.pol0_games as f64);
                let red = (frac_paired * extra_frac * r2).clamp(0.0, 0.65);
                var_mult *= 1.0 - red;
            }
        }
    }

    // 2. Unconditional deal-effect centering on tracked deals `0..24` (when no MFMC already absorbed them)
    if (var_mult - 1.0).abs() < 1e-9 && !u.sym_by_deal.is_empty() && u.sym_games > 0 {
        let mut eff_sum = 0.0;
        let mut cnt = 0usize;
        for (di, d_opt) in u.sym_by_deal.iter().enumerate().take(24) {
            if d_opt.is_some() {
                eff_sum += cv.deal_effect[pi][di][ch];
                cnt += 1;
            }
        }
        if cnt >= 3 && eff_sum.abs() > 1e-9 && !(ch != 0 && raw_val == 0.0 && u.sym_games >= 12) {
            let mean_eff = eff_sum / (u.sym_games.max(cnt) as f64);
            val -= mean_eff;
            var_mult *= 0.94;
        }
    }

    (val, var_mult.clamp(0.30, 1.0).sqrt())
}

/// Bivariate Empirical-Bayes Co-Kriging for discrete skill gap (`exp_minus_clb` or `clb_minus_pol`)
/// using continuous normalized score margin `Delta S` from the SAME duplicate-deal blocks!
/// Explicitly includes the within-match sampling-error correlation `rho_obs` (`s12 = cov_gm + cov_obs_gm`)
/// so same-match sampling luck is NEVER double-counted!
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn bivariate_margin_cokriging(
    mu_g: f64,
    var_g: f64,
    mu_m: f64,
    var_m: f64,
    rho_prior: f64,
    obs_g: f64,
    var_obs_g: f64,
    obs_m: f64,
    var_obs_m: f64,
    rho_obs: f64,
) -> (f64, f64) {
    let rp = rho_prior.clamp(-0.92, 0.92);
    let ro = rho_obs.clamp(-0.95, 0.95);
    let cov_gm = rp * (var_g * var_m).sqrt();
    let vog = var_obs_g.max(1e-8);
    let vom = var_obs_m.max(1e-8);
    let cov_obs_gm = ro * (vog * vom).sqrt();
    let s11 = var_g + vog;
    let s22 = var_m + vom;
    let s12 = cov_gm + cov_obs_gm;
    let det = (s11 * s22 - s12 * s12).max(1e-12);
    let inv11 = s22 / det;
    let inv22 = s11 / det;
    let inv12 = -s12 / det;

    // K_g = [var_g, cov_gm] * S^{-1}
    let k1 = var_g * inv11 + cov_gm * inv12;
    let k2 = var_g * inv12 + cov_gm * inv22;
    let post_g = mu_g + k1 * (obs_g - mu_g) + k2 * (obs_m - mu_m);
    let post_var_g = (var_g - (k1 * var_g + k2 * cov_gm)).max(1e-8);
    (post_g, post_var_g)
}

#[allow(clippy::too_many_arguments)]
fn build_feature_plan_spec(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bayes_worker::dup_deal_len_for_players;

    #[test]
    fn empirical_bayes_block_se_is_smooth_and_covers_all_5p_counts() {
        // Verify structural invariant: initial skill steps produce >= 3 duplicate-deal blocks for every p=2..=6
        let init_skill_n = [0usize, 0, 12, 12, 12, 15, 12];
        for (p, &n_init) in init_skill_n.iter().enumerate().skip(2) {
            let blocks = n_init / dup_deal_len_for_players(p);
            assert!(
                blocks >= 3,
                "player count {p}P initial skill step {n_init} gives only {blocks} < 3 blocks",
            );
        }

        // Smooth monotonic shrinkage across B = 1..10 (no discontinuous cliff at B = 3!)
        let mut prev = f64::INFINITY;
        for b in 1..=10 {
            let emp_se = Some((0.25f64 / (b as f64)).sqrt());
            let se = empirical_bayes_block_se(emp_se, b, 0.42, 0.015);
            assert!(se.is_finite() && se > 0.0);
            assert!(se <= prev + 1e-12, "EB SE increased at B={b}: {se} > {prev}");
            prev = se;
        }
        assert!(empirical_bayes_block_se(None, 0, 0.42, 0.015).is_infinite());
    }

    #[test]
    fn sherman_morrison_matches_direct_matrix_inversion() {
        let d = 5;
        let mut xtx = vec![0.0; d * d];
        for i in 0..d {
            xtx[i * d + i] = 2.0 + (i as f64) * 0.3;
        }
        xtx[1] = 0.4;
        xtx[d] = 0.4;
        xtx[2 * d + 4] = -0.3;
        xtx[4 * d + 2] = -0.3;
        let mut cov_sm = cholesky_invert(&xtx, d);

        let row = SparseRow {
            idx: vec![0, 2, 4],
            val: vec![1.0, 0.75, -0.5],
        };
        let noise_var = 0.5;
        sherman_morrison_update(&mut cov_sm, &row, d, noise_var);

        // Direct recomputation of (X^T X + x x^T / noise_var)^{-1}
        let mut xtx2 = xtx.clone();
        for (&ia, &va) in row.idx.iter().zip(row.val.iter()) {
            for (&ib, &vb) in row.idx.iter().zip(row.val.iter()) {
                xtx2[usize::from(ia) * d + usize::from(ib)] += (va * vb) / noise_var;
            }
        }
        let cov_direct = cholesky_invert(&xtx2, d);
        for i in 0..(d * d) {
            assert!(
                (cov_sm[i] - cov_direct[i]).abs() < 1e-10,
                "Sherman-Morrison mismatch at {i}: {} vs {}",
                cov_sm[i],
                cov_direct[i]
            );
        }
    }

    #[test]
    fn cokriging_5p_transfers_information_across_correlated_player_counts() {
        let mu = [70.0, 75.0, 76.0, 77.0, 78.0];
        // Strong 3P-6P correlation (r=0.85), weak 2P correlation (r=0.05)
        let mut sigma = [[0.0; 5]; 5];
        for i in 0..5 {
            sigma[i][i] = 16.0;
            for j in (i + 1)..5 {
                let r = if i == 0 { 0.05 } else { 0.85 };
                sigma[i][j] = r * 16.0;
                sigma[j][i] = r * 16.0;
            }
        }
        // Observe ONLY 4P (idx 2) = 86.0 (+10 above prior) with obs_var = 2.0
        let obs = [None, None, Some(86.0), None, None];
        let obs_var = [f64::INFINITY, f64::INFINITY, 2.0, f64::INFINITY, f64::INFINITY];
        let (pm, pc) = cokriging_update_5p(&mu, &sigma, &obs, &obs_var);

        // 4P moves strongly toward 86.0; 3P/5P/6P move strongly upward (+7.5 pts); 2P barely shifts (+0.4)
        assert!(pm[2] > 84.5 && pm[2] < 86.0);
        assert!(pm[1] > 82.0 && pm[3] > 84.0 && pm[4] > 85.0);
        assert!((pm[0] - 70.0).abs() < 1.0);
        // Posterior variances for 3P/5P/6P drop sharply (> 55% variance reduction!)
        assert!(pc[3][3] < sigma[3][3] * 0.45);
        // Cholesky factor of post_cov must exist cleanly
        assert!(try_cholesky_5x5(&pc).is_some());
    }

    #[test]
    fn bivariate_margin_cokriging_respects_same_match_obs_correlation() {
        // 1. Passing identical observation (`obs_m == obs_g`, `var_obs_m == var_obs_g`, `rho_obs -> 0.95`)
        //    must NOT fabricate fake variance reduction beyond scalar precision `0.020`!
        let (pg_dup, pv_dup) = bivariate_margin_cokriging(
            0.20, 0.04, 0.20, 0.04, 0.92, 0.30, 0.04, 0.30, 0.04, 0.95,
        );
        assert!(
            pv_dup >= 0.019,
            "bivariate co-kriging double-counted same-match luck: pv={pv_dup}"
        );
        assert!(pg_dup <= 0.305, "duplicate obs pushed mean past obs: {pg_dup}");

        // 2. When continuous margin has genuinely lower noise (`0.008` vs `0.04`) with realistic `rho_obs=0.82`
        //    and strong prior correlation (`rho_prior=0.92`), it cleanly reduces posterior variance!
        let (post_g, post_var) = bivariate_margin_cokriging(
            0.20, 0.04, 0.15, 0.03, 0.92, 0.25, 0.04, 0.30, 0.008, 0.82,
        );
        assert!(
            post_var < 0.017,
            "margin co-kriging failed to shrink variance when margin has higher SNR: {post_var}"
        );
        assert!(post_g > 0.24, "high observed margin should lift gap estimate: {post_g}");
    }

    #[test]
    fn hierarchical_ridge_v2_rbf_captures_distinct_per_p_interior_peaks() {
        let spec = FeaturePlanSpec {
            version: 2,
            dim: 9,
            main_end: 9,
            boards: vec!["pm9".to_owned()],
            turns: vec!["move-first".to_owned()],
            hazards: vec![],
            voids: vec![],
            hmoves: vec![],
            lucks: vec![],
            sks: vec![],
            cmds: vec![],
            decks: vec![],
            ladders: vec![],
            move_steps: vec![],
            power_uses: vec![],
            fresh_hexes: vec![],
            goal_swaps: vec![],
            use_cont_target: true,
            cont_target_center: 18.6,
            cont_target_scale: 5.0,
            target_min: 10,
            target_max: 30,
            target_rbf_knots: vec![10.0, 15.0, 20.0, 25.0, 30.0],
            target_rbf_length_scale: 4.5,
            target_rbf_in_z_space: false,
            interactions: vec![],
            target_slope_interactions: vec![],
        };
        let true_peaks: [f64; 7] = [0.0, 0.0, 26.0, 21.0, 18.0, 16.0, 14.0];
        let base_ax = V7Axes {
            board: "open".to_owned(),
            turn_order: "choice".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "stop".to_owned(),
            luck: "draw3-keep3".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-and-perim".to_owned(),
            command: "canon3".to_owned(),
            rules_weight: 2,
            know_how_override: String::new(),
            target_offset: 0,
            deck_exhaustion: String::new(),
            ..Default::default()
        };
        let mut rows = Vec::new();
        let mut obs_meta = Vec::new();
        for &p in &PLAYERS {
            for &t in &[10i16, 14, 18, 22, 26, 30] {
                let mut ax = base_ax.clone();
                if (t - 10) % 8 == 0 {
                    ax.board = "pm9".to_owned();
                }
                let row = eval_feature_sparse_for_cell(&spec, &ax, p, t);
                let dist = f64::from(t) - true_peaks[p];
                let y = 88.0 - 0.18 * dist * dist + if ax.board == "pm9" { -1.5 } else { 0.0 };
                rows.push(row);
                obs_meta.push((format!("cfg-{}", ax.board), p, t, y));
            }
        }
        let obs: Vec<PooledObs<'_>> = obs_meta
            .iter()
            .zip(rows.iter())
            .map(|((ck, p, tgt, y), r)| PooledObs {
                config_key: ck.as_str(),
                base_row: r,
                players: *p,
                target: *tgt,
                y: *y,
                se: 0.4,
            })
            .collect();
        let res = fit_hierarchical_ridge_and_project(&obs, &spec, 5.0, 75.0);
        // Verify each player count independently recovers its OWN interior peak within ±1 point!
        let mut curves: [Vec<(i16, f64)>; 5] = Default::default();
        for (pi, &p) in PLAYERS.iter().enumerate() {
            let fit = &res.per_p_fits[pi];
            assert_eq!(fit.dim, spec.dim);
            let mut best_t = 10i16;
            let mut best_y = f64::NEG_INFINITY;
            for t in 10..=30i16 {
                let row = eval_feature_sparse_for_cell(&spec, &base_ax, p, t);
                let (mu, var) = predict_ridge_sparse(fit, &row);
                assert!(mu.is_finite() && var.is_finite() && var > 0.0);
                curves[pi].push((t, mu));
                if mu > best_y {
                    best_y = mu;
                    best_t = t;
                }
            }
            assert!(
                (f64::from(best_t) - true_peaks[p]).abs() <= 1.0,
                "{p}P recovered peak T={best_t}, expected {}",
                true_peaks[p]
            );
        }
        let mono = solve_monotonic_targets(&curves);
        for w in PLAYERS.windows(2) {
            assert!(
                mono[w[0]] >= mono[w[1]],
                "monotonic DP violated: T[{}]={} < T[{}]={}",
                w[0],
                mono[w[0]],
                w[1],
                mono[w[1]]
            );
        }
    }

    #[test]
    fn solve_monotonic_targets_supports_both_directions_and_guards_empty() {
        // Non-decreasing peaks: higher player counts want higher targets!
        let inc_peaks: [i16; 5] = [12, 15, 18, 22, 26];
        let inc_curves: [Vec<(i16, f64)>; 5] = std::array::from_fn(|pi| {
            (10..=30i16)
                .map(|t| (t, 90.0 - 0.5 * f64::from((t - inc_peaks[pi]).pow(2))))
                .collect()
        });
        let inc = solve_monotonic_targets(&inc_curves);
        for (pi, &p) in PLAYERS.iter().enumerate() {
            assert_eq!(inc[p], inc_peaks[pi], "failed to recover non-decreasing {p}P");
        }
        // Guard against mismatched/empty curve lengths without panicking
        let bad: [Vec<(i16, f64)>; 5] = [vec![(10, 1.0)], vec![], vec![], vec![], vec![]];
        assert_eq!(solve_monotonic_targets(&bad), [0, 0, 24, 20, 18, 16, 15]);
    }

    #[test]
    fn condition_target_curve_1d_eliminates_pothole_evasion() {
        let t_min = 10i16;
        let n_t = 21usize;
        let prior_m = vec![85.0; n_t];
        let prior_v = vec![9.0; n_t]; // tau2 = 6.0, epi = 3.0
        // Measure t = 18 at 77.0 (-8 pts below prior!) with low sampling variance 0.5
        let (pm, pv) = condition_target_curve_1d(t_min, &prior_m, &prior_v, 6.0, &[(18, 77.0, 0.5)]);
        let m18 = pm[(18 - t_min) as usize];
        let m19 = pm[(19 - t_min) as usize];
        let m28 = pm[(28 - t_min) as usize];
        // t = 19 must be dragged down strongly along with t = 18 (no pothole evasion!)
        assert!(m18 < 78.0, "t=18 did not update toward obs: {m18}");
        assert!(
            (m19 - m18).abs() < 1.0 && m19 < 78.5,
            "t=19 evaded t=18 negative residual (pothole evasion!): m18={m18}, m19={m19}"
        );
        // Far-away t = 28 still inherits ruleset-level shift while retaining more uncertainty
        assert!(m28 < 80.5, "far target failed to inherit ruleset residual: {m28}");
        assert!(pv[(19 - t_min) as usize] < prior_v[0] * 0.35);
        assert!(pv[(28 - t_min) as usize] > pv[(19 - t_min) as usize]);
    }

    #[test]
    fn predict_ridge_target_curve_exact_matches_predict_ridge_sparse_bit_for_bit() {
        let spec = build_feature_plan_spec(
            &["pm18".to_owned()],
            &["play-then-move".to_owned(), "move-first".to_owned()],
            &["all-three".to_owned()],
            &["auto-replace".to_owned()],
            &["ricochet".to_owned()],
            &["draw3-keep3".to_owned()],
            &["know-how|self-or-perim|".to_owned()],
            &["hijack3".to_owned()],
            &["no-reshuffle-sd".to_owned()],
            &["6".to_owned()],
            &["optional".to_owned()],
            &["once-per-turn".to_owned()],
            &["draw2-pick1".to_owned()],
            &["know-how".to_owned()],
            TargetRangeConfig {
                min: 10,
                max: 45,
                coarse_step: 1,
            },
        );
        let dim = spec.dim;
        let mut rng = Mulberry32::new(0x1234_5678);
        let beta: Vec<f64> = (0..dim).map(|_| rng.next_f64() * 2.0 - 1.0).collect();
        // Build a valid SPD covariance matrix `A * A^T + 0.1 I`
        let mut a = vec![0.0f64; dim * 6];
        for v in &mut a {
            *v = rng.next_f64() - 0.5;
        }
        let mut cov_beta = vec![0.0f64; dim * dim];
        for i in 0..dim {
            for j in 0..dim {
                let mut s = if i == j { 0.15 } else { 0.0 };
                for k in 0..6 {
                    s += a[i * 6 + k] * a[j * 6 + k];
                }
                cov_beta[i * dim + j] = s;
            }
        }
        let fit = RidgeFit {
            beta,
            cov_beta,
            dim,
            n_obs: 500,
            tau2: 1.25,
        };
        let ax = V7Axes {
            board: "pm18".to_owned(),
            turn_order: "play-then-move".to_owned(),
            hazards: "all-three".to_owned(),
            void_rule: "auto-replace".to_owned(),
            hazard_move: "ricochet".to_owned(),
            luck: "draw3-keep3".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            command: "hijack3".to_owned(),
            deck_exhaustion: "no-reshuffle-sd".to_owned(),
            move_steps: "5".to_owned(),
            power_use: "optional".to_owned(),
            fresh_hex: "once-per-turn".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            ..V7Axes::default()
        };
        let base = precompute_rule_base(&spec, &ax);
        let basis = TargetCurveBasis::new(&spec, 10, 45);
        let mut fast_m = Vec::new();
        let mut fast_v = Vec::new();
        for (pi, &p) in PLAYERS.iter().enumerate() {
            predict_ridge_target_curve_exact(
                &fit,
                &base,
                &spec,
                pi,
                &basis,
                -100.0,
                100.0,
                &mut fast_m,
                &mut fast_v,
            );
            for (ti, t) in (10i16..=45i16).enumerate() {
                let row = eval_feature_sparse_from_base(&spec, &base, p, t);
                let (ref_m, ref_v) = predict_ridge_sparse(&fit, &row);
                assert!(
                    (fast_m[ti] - ref_m.clamp(-100.0, 100.0)).abs() < 1e-11,
                    "mean mismatch p={p} t={t}: {} vs {}",
                    fast_m[ti],
                    ref_m
                );
                assert!(
                    (fast_v[ti] - ref_v.max(1e-8)).abs() < 1e-11,
                    "var mismatch p={p} t={t}: {} vs {}",
                    fast_v[ti],
                    ref_v
                );
            }
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(32))]

        #[test]
        fn weighted_ridge_is_invariant_to_observation_order(
            seed in proptest::prelude::any::<u64>(),
            perm_seed in proptest::prelude::any::<u64>(),
        ) {
            let dim = 5usize;
            let n = 20usize;
            let mut rng = Mulberry32::new(seed as u32 ^ ((seed >> 32) as u32) ^ 0x517c_c1b7);
            let mut rows = Vec::with_capacity(n);
            let mut ys = Vec::with_capacity(n);
            let mut ses = Vec::with_capacity(n);
            for _ in 0..n {
                let mut idx = vec![0u16];
                let mut val = vec![1.0f64];
                for col in 1..dim {
                    if rng.next_f64() < 0.55 {
                        idx.push(col as u16);
                        val.push(rng.next_f64() * 2.0 - 1.0);
                    }
                }
                let y = 10.0 + val.iter().sum::<f64>() * 1.5 + (rng.next_f64() - 0.5);
                let se = 0.15 + rng.next_f64() * 0.6;
                rows.push(SparseRow { idx, val });
                ys.push(y);
                ses.push(se);
            }

            let mut order: Vec<usize> = (0..n).collect();
            let mut prng = Mulberry32::new(perm_seed as u32 ^ ((perm_seed >> 32) as u32) ^ 0x9e37);
            for i in (1..n).rev() {
                let j = ((prng.next_f64() * ((i + 1) as f64)) as usize).min(i);
                order.swap(i, j);
            }
            let p_rows: Vec<SparseRow> = order.iter().map(|&i| rows[i].clone()).collect();
            let p_ys: Vec<f64> = order.iter().map(|&i| ys[i]).collect();
            let p_ses: Vec<f64> = order.iter().map(|&i| ses[i]).collect();

            let row_refs: Vec<&SparseRow> = rows.iter().collect();
            let p_row_refs: Vec<&SparseRow> = p_rows.iter().collect();
            let csr1 = pack_csr_matrix(&row_refs, dim);
            let csr2 = pack_csr_matrix(&p_row_refs, dim);
            let f1 = fit_weighted_ridge_sparse(&csr1, &ys, &ses, 1.0, dim);
            let f2 = fit_weighted_ridge_sparse(&csr2, &p_ys, &p_ses, 1.0, dim);

            proptest::prop_assert!((f1.tau2 - f2.tau2).abs() < 1e-8);
            for c in 0..dim {
                proptest::prop_assert!((f1.beta[c] - f2.beta[c]).abs() < 1e-8);
            }
        }

        #[test]
        fn gp_1d_conditioning_monotonically_reduces_variance_and_handles_duplicates(
            obs_t1 in 10i16..=30i16,
            obs_t2 in 10i16..=30i16,
            obs_y1 in 15.0f64..80.0f64,
            obs_y2 in 15.0f64..80.0f64,
            se1 in 0.2f64..6.0f64,
            se2 in 0.2f64..6.0f64,
        ) {
            let t_min = 10i16;
            let t_max = 30i16;
            let n_t = (t_max - t_min + 1) as usize;
            let prior_m = vec![42.0f64; n_t];
            let prior_v = vec![16.0f64; n_t];
            let obs = vec![(obs_t1, obs_y1, se1), (obs_t2, obs_y2, se2)];
            let (post_m, post_v) = condition_target_curve_1d(
                t_min,
                &prior_m,
                &prior_v,
                4.0,
                &obs,
            );
            for i in 0..n_t {
                proptest::prop_assert!(post_m[i].is_finite());
                proptest::prop_assert!(post_v[i].is_finite() && post_v[i] > 0.0);
                proptest::prop_assert!(
                    post_v[i] <= prior_v[i] + 1e-9,
                    "posterior variance {} exceeded prior variance {}",
                    post_v[i],
                    prior_v[i]
                );
            }
        }

        #[test]
        fn try_cholesky_invert_never_panics_or_emits_nan_on_ill_conditioned_inputs(
            vals in proptest::collection::vec(-5.0f64..5.0f64, 16..=16),
            inject_nan in proptest::prelude::any::<bool>(),
        ) {
            let n = 4usize;
            // Construct arbitrary (possibly indefinite or singular) symmetric matrix
            let mut m = vec![0.0f64; n * n];
            for i in 0..n {
                for j in 0..n {
                    m[i * n + j] = f64::midpoint(vals[i * n + j], vals[j * n + i]);
                }
            }
            if inject_nan {
                m[0] = f64::NAN;
            }
            let inv = cholesky_invert(&m, n);
            proptest::prop_assert_eq!(inv.len(), n * n);
            for &x in &inv {
                proptest::prop_assert!(x.is_finite(), "cholesky_invert emitted non-finite {x}");
            }
        }

        #[test]
        fn solve_monotonic_targets_always_produces_global_monotonic_schedule_in_range(
            utils in proptest::collection::vec(-50.0f64..100.0f64, 50..=50),
        ) {
            let curves: [Vec<(i16, f64)>; 5] = std::array::from_fn(|pi| {
                (0..10usize)
                    .map(|ti| (12 + ti as i16, utils[pi * 10 + ti]))
                    .collect()
            });
            let sched = solve_monotonic_targets(&curves);
            for &p in &PLAYERS {
                proptest::prop_assert!(sched[p] >= 12 && sched[p] <= 21);
            }
            let non_inc = (0..4).all(|i| sched[PLAYERS[i]] >= sched[PLAYERS[i + 1]]);
            let non_dec = (0..4).all(|i| sched[PLAYERS[i]] <= sched[PLAYERS[i + 1]]);
            proptest::prop_assert!(
                non_inc || non_dec,
                "schedule {sched:?} violated global monotonicity"
            );
        }
    }

    #[test]
    fn pooled_design_matrix_fit_matches_direct_fit_bit_for_bit() {
        let spec = FeaturePlanSpec {
            version: 2,
            dim: 9,
            main_end: 9,
            boards: vec!["pm9".to_owned()],
            turns: vec!["move-first".to_owned()],
            hazards: vec![],
            voids: vec![],
            hmoves: vec![],
            lucks: vec![],
            sks: vec![],
            cmds: vec![],
            decks: vec![],
            ladders: vec![],
            move_steps: vec![],
            power_uses: vec![],
            fresh_hexes: vec![],
            goal_swaps: vec![],
            use_cont_target: true,
            cont_target_center: 18.6,
            cont_target_scale: 5.0,
            target_min: 10,
            target_max: 30,
            target_rbf_knots: vec![10.0, 15.0, 20.0, 25.0, 30.0],
            target_rbf_length_scale: 4.5,
            target_rbf_in_z_space: false,
            interactions: vec![],
            target_slope_interactions: vec![],
        };
        let base_ax = V7Axes {
            board: "open".to_owned(),
            turn_order: "choice".to_owned(),
            hazards: "physical-only".to_owned(),
            void_rule: "optional-swap".to_owned(),
            hazard_move: "stop".to_owned(),
            luck: "draw3-keep3".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: "perim-only".to_owned(),
            command: "hijack3".to_owned(),
            rules_weight: 8,
            know_how_override: String::new(),
            target_offset: 0,
            deck_exhaustion: String::new(),
            ..Default::default()
        };
        let mut design_rows = Vec::new();
        let mut ys = Vec::new();
        let mut ses = Vec::new();
        let mut r_idx = Vec::new();
        for &p in &PLAYERS {
            for &t in &[12i16, 16, 20, 24, 28] {
                let mut ax = base_ax.clone();
                if (t + p as i16) % 3 == 0 {
                    ax.board = "pm9".to_owned();
                }
                let sp = eval_feature_sparse_for_cell(&spec, &ax, p, t);
                let idx = design_rows.len();
                design_rows.push((format!("cfg-{}", ax.board), sp, p));
                r_idx.push(idx);
                ys.push(84.0 + (idx as f64) * 0.25 - (p as f64) * 0.4);
                ses.push(0.35 + ((idx % 3) as f64) * 0.12);
            }
        }
        let obs: Vec<PooledObs<'_>> = design_rows
            .iter()
            .enumerate()
            .map(|(i, (rk, sp, p))| PooledObs {
                config_key: rk.as_str(),
                base_row: sp,
                players: *p,
                target: 12 + ((i % 5) as i16) * 4,
                y: ys[i],
                se: ses[i],
            })
            .collect();
        let direct = fit_hierarchical_ridge_and_project(&obs, &spec, 6.0, 80.0);
        let design = build_pooled_design_matrix(&design_rows, &spec);
        let shared =
            fit_hierarchical_ridge_from_design(&design, &r_idx, &ys, &ses, &spec, 6.0, 80.0);
        for pi in 0..5 {
            assert_eq!(direct.per_p_fits[pi].dim, shared.per_p_fits[pi].dim);
            for (a, b) in direct.per_p_fits[pi]
                .beta
                .iter()
                .zip(shared.per_p_fits[pi].beta.iter())
            {
                assert!(
                    (a - b).abs() < 1e-11,
                    "beta mismatch at p_idx={pi}: direct={a} shared={b}"
                );
            }
            for (a, b) in direct.per_p_fits[pi]
                .cov_beta
                .iter()
                .zip(shared.per_p_fits[pi].cov_beta.iter())
            {
                assert!(
                    (a - b).abs() < 1e-11,
                    "cov_beta mismatch at p_idx={pi}: direct={a} shared={b}"
                );
            }
        }
    }
}
