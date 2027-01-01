use super::canaries::MechanicActivationTotals;
use crate::bayes_worker::{CellOutput, block_size_for_players};
use crate::explorer_publish::cell_match_counts;
use anyhow::{Context, Result};
use lablife_audience::{AvatarCohortDeck, BggCqrModelV3, PlayerCountTelemetrySlice};
use lablife_core::fnv1a_32;
use lablife_lab::surrogate::{
    AiCellScore, BoardId, CartesianSpace, FeaturePlanSpec, GridConfig, MetricId, MetricVec,
    NUM_METRICS, PRIMARY_PLAYERS, SweepConfig, semantic_cell_key,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

pub const COST_FACTOR: [f64; 7] = [1.0, 1.0, 1.45, 1.0, 1.0, 1.05, 1.15];
/// Initial full-skill step per player count (guaranteed >= 3 duplicate-deal blocks for every p=2..=6!).
pub const INIT_SKILL_STEP_N: [usize; 7] = [12, 12, 12, 12, 12, 15, 12];
/// Phase-1 `Sym` micro-scout games per cell (`Sym` is symmetric across all `p` seats in every game;
/// `3` games gives `df=2` empirical variance at 1.67x higher scout coverage/sec with zero bias!).
pub const SYM_SCOUT_N: usize = 3;
/// Paired-CRN `pol0` (`sims=0`) proxy games disabled (`0`): across 228,350 paired CRN deals in v10,
/// within-cell `R^2` was `0.000..0.008` (< 0.02 MFMC threshold), so `pol0` gave 0% variance
/// reduction while consuming ~10% of GPU leaves and ~78% of CPU game setups.
pub const POL0_PROXY_TARGET_N: usize = 0;
/// Minimum `P(gate_pass | Sym)` required before graduating a `Sym`-scouted cell to expensive `Ec/Cp/Mix`.
pub const SYM_SCOUT_GATE_THRESHOLD: f64 = 0.10;

/// Rounds `max_cell_n` up to the nearest exact multiple of `block_size_for_players(p)`
/// so `bayes_worker`'s duplicate-deal block-alignment invariant is ALWAYS satisfied
/// (e.g., `LLLab`'s `36g` preset aligns to `40` for 5P where `bsz = 5`).
#[inline]
pub const fn cap_for_players(max_cell_n: usize, p: usize) -> usize {
    let bsz = block_size_for_players(p);
    let m = if max_cell_n > bsz { max_cell_n } else { bsz };
    m.div_ceil(bsz) * bsz
}

#[inline]
pub fn cell_total_measured_games(h: &CellOutput) -> usize {
    let (sym, ec, cp) = cell_match_counts(h);
    if h.row.players == 2 {
        sym + ec + cp
    } else {
        sym + ec
    }
}

#[inline]
pub fn cell_has_skill_data(h: &CellOutput) -> bool {
    let (_, ec, cp) = cell_match_counts(h);
    ec > 0 && cp > 0
}

/// Records a WAL cell in the semantic lookup map, comparing total measured games across
/// `(sym, ec, cp)` + `pol0` tie-breaker so a Sym-only scout NEVER overwrites a richer full-skill cell!
pub fn record_cell(map: &mut BTreeMap<String, CellOutput>, c: CellOutput) {
    let sk = semantic_cell_key(&c.row.axes, c.row.players, c.row.target);
    let replace = map.get(&sk).is_none_or(|prev| {
        (cell_total_measured_games(&c), c.uncertainty.pol0_games)
            >= (cell_total_measured_games(prev), prev.uncertainty.pol0_games)
    });
    if replace {
        map.insert(sk, c);
    }
}

#[derive(Debug, Clone)]
pub struct BayesExploreCliConfig {
    pub checkpoint: PathBuf,
    pub model_label: String,
    pub state_dir: PathBuf,
    pub sweep_config_path: PathBuf,
    pub sqlite_path: PathBuf,
    pub loops_path: PathBuf,
    pub sweep_status_path: PathBuf,
    pub cohorts_path: PathBuf,
    pub wave: u8,
    pub workers: usize,
    pub fibers_per_bank: usize,
    pub max_iterations: u64,
    pub max_games: u64,
    pub mc_draws: usize,
    pub continuous: bool,
    pub dry_run: bool,
    pub load_wal_in_dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConvergencePoint {
    pub iteration: u64,
    pub cumulative_games: u64,
    pub measured_configs: usize,
    pub pareto_hypervolume: f64,
    pub top_eb5: f64,
    pub top_joint5: f64,
    pub top_joint5_ci90: [f64; 2],
    pub frontier_width_mean: f64,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_note: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BggGradVec {
    pub turns: f64,
    pub sd_plus_draw: f64,
    pub unclamp_loss: f64,
    pub void_live: f64,
    pub ded: f64,
    pub max_fizzle: f64,
    pub dead_ends: f64,
    pub voids: f64,
    pub skill_lift: f64,
    pub scoring_rate: f64,
}

#[derive(Debug, Clone)]
pub struct PosteriorCell {
    pub n: usize,
    pub ec_n: usize,
    /// Total Phase-1 `Sym` scout games across ALL targets `t in [t_min, t_max]` on `(R, p)`.
    pub curve_sym_n: usize,
    /// Total full-skill `Ec/Mix` games across ALL targets `t in [t_min, t_max]` on `(R, p)`.
    pub curve_ec_n: usize,
    /// Maximum 1D target-curve `p_ok` across all `t in [t_min, t_max]` on `(R, p)`.
    pub curve_max_p_ok: f64,
    pub post_mean: [f64; NUM_METRICS],
    pub prior_pm: f64,
    pub point_ai: AiCellScore,
    pub pm_draws: Vec<f32>,
    pub bgg_delta_draws: Vec<f32>,
    pub ok_draws: Vec<u8>,
    pub pm_mean: f64,
    pub se_pm: f64,
    pub ci90_pm: [f64; 2],
    pub p_ok: f64,
}

#[inline]
pub fn stage3_mc_seed(config_key: &str) -> u32 {
    0x9e37_79b9u32 ^ fnv1a_32(config_key).wrapping_mul(2_654_435_761)
}

#[inline]
pub fn is_pruned_scout_cell(pc: &PosteriorCell) -> bool {
    pc.curve_sym_n > 0
        && pc.curve_ec_n == 0
        && pc.p_ok < SYM_SCOUT_GATE_THRESHOLD
        && pc.curve_max_p_ok < SYM_SCOUT_GATE_THRESHOLD
}

#[inline]
pub fn is_pruned_scout_rule(cells: &[PosteriorCell; 5], p_gate_pass: f64) -> bool {
    let active = &cells[..PRIMARY_PLAYERS.len()];
    active.iter().any(is_pruned_scout_cell)
        && active.iter().all(|pc| pc.curve_ec_n == 0)
        && p_gate_pass < SYM_SCOUT_GATE_THRESHOLD
}

pub fn lookup_manifest_model_info(ckpt: &Path) -> Option<(String, String)> {
    let p = [
        "data/models/manifest.toml",
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/models/manifest.toml"
        ),
    ]
    .into_iter()
    .map(Path::new)
    .find(|p| p.exists())?;
    let manifest =
        lablife_core::ModelManifest::from_toml_str(&std::fs::read_to_string(p).ok()?).ok()?;
    let ckpt_s = ckpt.to_string_lossy();
    manifest
        .models
        .iter()
        .find(|(_, m)| ckpt_s.ends_with(&m.path) || m.path.ends_with(ckpt_s.as_ref()))
        .map(|(id, m)| (id.as_str().to_owned(), m.sha256.clone()))
}

pub fn format_loop5_model_name(model_label: &str) -> String {
    let stem = model_label
        .strip_suffix(".llnn")
        .or_else(|| model_label.strip_suffix(".laz"))
        .unwrap_or(model_label);
    if let Some(pos) = stem.rfind("-v") {
        let ver = &stem[pos + 2..];
        if !ver.is_empty() && ver.chars().all(|c| c.is_ascii_digit()) {
            return format!("v{ver} AlphaZero");
        }
    }
    format!("{stem} AlphaZero")
}

#[inline]
pub const fn adaptive_publish_cadence(measured_cells: usize) -> u64 {
    match measured_cells {
        160_000.. => 12,
        80_000.. => 10,
        40_000.. => 8,
        15_000.. => 6,
        2_000.. => 3,
        _ => 1,
    }
}

/// Host-aware default `--workers` for `bayes-explore`: reserves 2 cores for the Metal server,
/// background publisher, and OS on `>= 12`-core hosts while preserving `8` on smaller hosts.
#[inline]
#[must_use]
pub const fn default_bayes_workers(total_cores: usize) -> usize {
    if total_cores >= 12 {
        let target = total_cores.saturating_sub(2);
        if target < 8 {
            8
        } else if target > 12 {
            12
        } else {
            target
        }
    } else {
        8
    }
}

#[must_use]
pub fn system_default_bayes_workers() -> usize {
    let cores = std::thread::available_parallelism().map_or(8, usize::from);
    default_bayes_workers(cores)
}

/// Sizes the background surrogate `prep_pool` to avoid starving Metal worker threads for P-cores.
#[inline]
#[must_use]
pub const fn recommended_prep_threads(total_cores: usize, workers: usize) -> usize {
    let headroom = total_cores.saturating_sub(workers);
    if headroom < 2 {
        2
    } else if headroom > 4 {
        4
    } else {
        headroom
    }
}

#[inline]
pub fn round_n(x: f64, mult: f64) -> f64 {
    (x * mult).round() / mult
}

pub fn to_telemetry_slice(p: usize, raw_m: &[f64; NUM_METRICS]) -> PlayerCountTelemetrySlice {
    let m = MetricVec(*raw_m);
    let lift = (0.5 * m[MetricId::ExpMinusClb] + 0.5 * m[MetricId::ClbMinusPol]).clamp(0.0, 1.0);
    let skill_wr = 1.0 / (p as f64) + (1.0 - 1.0 / (p as f64)) * lift;
    PlayerCountTelemetrySlice {
        player_count: p,
        avg_turns: m[MetricId::Turns],
        dead_ends_per_game: m[MetricId::DeadEnds],
        voids_per_game: m[MetricId::Voids],
        sudden_death_rate: m[MetricId::SdPlusDraw] * 0.9,
        deadlock_or_timeout_rate: m[MetricId::SdPlusDraw] * 0.1,
        // `MaxFizzle` is the worst single power out of 16 (~3x the mean power fizzle rate).
        mean_power_fizzle_rate: m[MetricId::MaxFizzle] * 0.35,
        skill_win_rate: Some(skill_wr),
        negative_sting_turn_rate: Some(m[MetricId::UnclampLoss]),
        dead_end_dodge_rate_per_100_turns: Some(m[MetricId::Ded]),
        void_rate_when_goal_live_per_100_turns: Some(m[MetricId::VoidLive]),
        scoring_turn_rate: Some(m[MetricId::ScoringRate]),
    }
}

pub fn load_sweep_config_with_mtime(path: &Path) -> Result<(SweepConfig, Option<SystemTime>)> {
    let meta = std::fs::metadata(path)
        .with_context(|| format!("stat sweep-config at {}", path.display()))?;
    let mtime = meta.modified().ok();
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("read sweep-config at {}", path.display()))?;
    let cfg: SweepConfig = serde_json::from_str(&raw)
        .with_context(|| format!("parse sweep-config JSON at {}", path.display()))?;
    Ok((cfg, mtime))
}

#[derive(Debug, Clone)]
pub struct WeightedCellCandidate {
    pub cfg: Arc<GridConfig>,
    pub p: usize,
    pub target: i16,
    pub p_ok: f64,
    pub w_front: f64,
    pub w_equal: f64,
}

#[derive(Debug, Clone)]
pub struct TargetCurvePoint {
    pub target: i16,
    pub n: usize,
    pub sym_n: usize,
    pub ec_n: usize,
    pub pm: f64,
    pub se: f64,
    pub ci90: [f64; 2],
    pub turns: f64,
    pub p95: f64,
    pub sd_pct: f64,
    pub skill: f64,
    pub pacing: f64,
    pub arc: f64,
    pub fairness: f64,
    pub loss_pct: f64,
    pub p_ok: f64,
    pub bgg_delta: f64,
    pub joint_p: f64,
}

#[derive(Debug, Clone)]
pub struct RulesetTargetOpt {
    pub optimal: [i16; 7],
    pub monotonic: [i16; 7],
    pub at_bounds: [bool; 5],
    /// Exact 1D GP pseudo-observations at `optimal[p]` (extracted from conditioning on off-peak WAL
    /// targets of `(R, p)`) so Stage 3's `5x5` Co-Kriging never loses off-peak WAL measurements.
    pub gp_pseudo_obs: [[Option<(f64, f64)>; NUM_METRICS]; 5],
    pub distinct_targets_measured: usize,
    pub curve_sym_n: [usize; 5],
    pub curve_ec_n: [usize; 5],
    pub curve_max_p_ok: [f64; 5],
}

pub struct CfgStat {
    pub ci: usize,
    pub j_mean: f64,
    pub j_sd: f64,
    pub j_ci90: [f64; 2],
    pub j_ci95: [f64; 2],
    pub ai_mean: f64,
    pub prior_ai_mean: f64,
    pub ai_se: f64,
    pub ai_ci90: [f64; 2],
    pub ai_ci95: [f64; 2],
    pub bgg_ci90: [f64; 2],
    pub p_gate_pass: f64,
    pub p_pareto: f64,
    pub p_top_k: f64,
    pub min_cell_n: usize,
    pub max_cell_n: usize,
    pub total_cell_games: usize,
    pub rule_has_wal_games: bool,
    pub rule_total_games: usize,
    pub next_target_p: usize,
}

pub type JointDrawTuple = (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u8>);

pub struct SnapshotPlan {
    pub is_lazy_mode: bool,
    pub feature_plan: FeaturePlanSpec,
    pub frontier_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    pub measured_equal_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    pub all_exact_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    pub unmeas_board_count: HashMap<BoardId, usize>,
    pub u_eff_by_board: HashMap<BoardId, usize>,
    pub avg_unmeas_equal_w: HashMap<BoardId, f64>,
    pub measured_keys_by_board: HashMap<BoardId, HashSet<String>>,
    /// Base `dim x dim` parameter covariance from the hierarchical surrogate for Sherman-Morrison
    /// D-optimal equalization (`x^T Cov_eff x / cost_p`).
    pub d_opt_cov: Vec<f64>,
    pub d_opt_dim: usize,
    /// Per-player-count turns surrogate weights (`beta`) so Lazy D-optimal scouting selects each
    /// unmeasured config's own rule-aware target (`turns_hat ~= 46`) instead of fixed canonical `[24,20,18,16,15]`.
    pub turns_beta_by_p: [Vec<f64>; 5],
    pub turns_n_obs: usize,
    pub has_any_eligible: bool,
}

pub struct PubRequest {
    pub status: &'static str,
    pub sweep_cfg: SweepConfig,
    pub space: CartesianSpace,
    pub board_weights: HashMap<BoardId, f64>,
    pub delta_cells: Vec<CellOutput>,
    pub iteration: u64,
    pub total_games: u64,
    pub total_leaves: u64,
    pub last_evals_per_sec: f64,
    pub last_games_per_sec: f64,
    pub last_batch_summary: String,
    pub last_config_warning: Option<String>,
    pub mechanic_totals: Option<MechanicActivationTotals>,
}

/// Borrowed immutable snapshot inputs threaded cleanly across all focused snapshot stages.
pub struct SnapshotCtx<'a> {
    pub status: &'a str,
    pub cfg: &'a BayesExploreCliConfig,
    pub sweep_cfg: &'a SweepConfig,
    pub space: &'a CartesianSpace,
    pub board_weights: &'a HashMap<BoardId, f64>,
    pub measured: &'a BTreeMap<String, CellOutput>,
    pub cohort_deck: &'a AvatarCohortDeck,
    pub cohort_ids: &'a [String],
    pub cqr_model: Option<&'a BggCqrModelV3>,
    pub bgg_grad_by_p: &'a HashMap<usize, BggGradVec>,
    pub raw_other_loops: &'a [serde_json::Value],
    pub iteration: u64,
    pub total_games: u64,
    pub total_leaves: u64,
    pub last_evals_per_sec: f64,
    pub last_games_per_sec: f64,
    pub last_batch_summary: &'a str,
    pub last_config_warning: Option<&'a str>,
    pub mechanic_totals: Option<&'a MechanicActivationTotals>,
}

impl SnapshotCtx<'_> {
    #[inline]
    pub fn lookup_measured_at(&self, c: &GridConfig, p: usize, t: i16) -> Option<&CellOutput> {
        self.measured.get(&semantic_cell_key(&c.axes, p, t))
    }

    #[inline]
    pub fn lookup_measured(&self, c: &GridConfig, p: usize) -> Option<&CellOutput> {
        self.lookup_measured_at(c, p, c.targets_by_p[p])
    }
}
