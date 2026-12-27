use lablife_audience::RulesetAxes;
use lablife_core::RulesetConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const EXACT_ENUM_THRESHOLD: usize = 10_000;
pub const MAX_PERSISTED_SURROGATES: usize = 2_500;
pub const CARRY_OVER_PER_BOARD: usize = 400;
pub const NEIGHBOR_LEADERS_PER_BOARD: usize = 24;
pub const NEIGHBOR_CAP_PER_BOARD: usize = 300;
pub const PROBE_TOTAL_BUDGET: usize = 2_000;
pub const TOP_K_KITS: usize = 4;
pub const PLAYERS: [usize; 5] = [2, 3, 4, 5, 6];
/// Active box player counts (`2P..=5P` multiplayer, paired with `1P` solo on the `1-5P + 8 Minis` box).
pub const PRIMARY_PLAYERS: [usize; 4] = [2, 3, 4, 5];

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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
    #[serde(default)]
    pub market_mode: Vec<String>,
    #[serde(default)]
    pub chapters_mode: Vec<String>,
    #[serde(default)]
    pub side_hustle_mode: Vec<String>,
    #[serde(default)]
    pub greed_reinvention: Vec<String>,
    #[serde(default)]
    pub last_lap_finale: Vec<String>,
    #[serde(default)]
    pub mid_stride_play: Vec<String>,
    #[serde(default)]
    pub creativity_mode: Vec<String>,
    #[serde(default)]
    pub faith_mode: Vec<String>,
    #[serde(default)]
    pub two_player_mode: Vec<String>,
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

fn default_rbf_length_scale() -> f64 {
    5.0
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
    #[serde(default)]
    pub market_modes: Vec<String>,
    #[serde(default)]
    pub chapters_modes: Vec<String>,
    #[serde(default)]
    pub side_hustle_modes: Vec<String>,
    #[serde(default)]
    pub greed_reinventions: Vec<String>,
    #[serde(default)]
    pub last_lap_finales: Vec<String>,
    #[serde(default)]
    pub mid_stride_plays: Vec<String>,
    #[serde(default)]
    pub creativity_modes: Vec<String>,
    #[serde(default)]
    pub faith_modes: Vec<String>,
    #[serde(default)]
    pub two_player_modes: Vec<String>,
    pub use_cont_target: bool,
    pub cont_target_center: f64,
    pub cont_target_scale: f64,
    pub target_min: i16,
    pub target_max: i16,
    #[serde(default)]
    pub target_rbf_knots: Vec<f64>,
    #[serde(default = "default_rbf_length_scale")]
    pub target_rbf_length_scale: f64,
    #[serde(default)]
    pub target_rbf_in_z_space: bool,
    #[serde(default)]
    pub interactions: Vec<FeatureInteractionSpec>,
    #[serde(default)]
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
    pub luck: String,
    pub slot: String,
    pub mode: String,
    pub kh_ov: String,
    pub slug: String,
    pub sk_key: String,
    pub combo_key: String,
}

#[derive(Debug, Clone)]
pub struct HazardVoidPair {
    pub hazards: String,
    pub void_rule: String,
    pub goal_swap: String,
    pub market_mode: String,
    pub creativity_mode: String,
    pub coherent: bool,
}

/// Non-reference categorical domains passed into `build_feature_plan_spec`.
#[derive(Debug, Clone, Default)]
pub struct FeaturePlanDomains<'a> {
    pub boards: &'a [String],
    pub turns: &'a [String],
    pub hazards: &'a [String],
    pub voids: &'a [String],
    pub hmoves: &'a [String],
    pub lucks: &'a [String],
    pub sks: &'a [String],
    pub cmds: &'a [String],
    pub decks: &'a [String],
    pub move_steps: &'a [String],
    pub power_uses: &'a [String],
    pub fresh_hexes: &'a [String],
    pub goal_swaps: &'a [String],
    pub slots: &'a [String],
    pub market_modes: &'a [String],
    pub chapters_modes: &'a [String],
    pub side_hustle_modes: &'a [String],
    pub greed_reinventions: &'a [String],
    pub last_lap_finales: &'a [String],
    pub mid_stride_plays: &'a [String],
    pub creativity_modes: &'a [String],
    pub faith_modes: &'a [String],
    pub two_player_modes: &'a [String],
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
    pub axes: RulesetAxes,
    pub ruleset: RulesetConfig,
    pub sparse: SparseRow,
}
