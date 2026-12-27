//! Pure-Rust Streaming Rate-Shrunk Bayesian Explorer (`lablife-az bayes-explore`).
//!
//! Eliminates Node/TypeScript IPC and TS/Rust rule-mapping duplication:
//! - Reads and hot-reloads `sweep-config.json` (uncapped mixed-radix Cartesian space)
//! - Runs `BayesWorkerEngine` directly in-process on Metal GPU
//! - Fits Rayon-parallelized CSR sparse weighted ridge surrogates (22 AI metrics x 5 player counts + 23 audience metrics)
//! - Publishes atomic `sqlx` SQLite WAL snapshots to `v9-sweep.sqlite` alongside `loops.json` & `sweep-status.json`.

use crate::audience::{
    AudienceInput, AvatarCohortDeck, PlayerCountTelemetrySlice, RankedAudienceResult,
    evaluate_single_permutation, rank_permutations_on_audience_pareto_frontier,
};
use crate::bayes_sqlite::{
    SqliteConfigRow, SqliteSurrogateRow, SqliteTargetCurveRow, SweepSqliteWriter,
};
use crate::bayes_surrogate::{
    AiCellScore, BoardId, CANON_TARGET_BY_P, CARRY_OVER_PER_BOARD, CartesianSpace,
    CrnControlVariateStats, EXACT_ENUM_THRESHOLD, FeaturePlanSpec, GridConfig,
    HierarchicalRidgeResult, MAX_PERSISTED_SURROGATES, METRIC_BASE_PRIOR_SD, METRIC_BOUNDS,
    METRIC_NAMES, MetricId, MetricVec, Mulberry32, NEIGHBOR_CAP_PER_BOARD,
    NEIGHBOR_LEADERS_PER_BOARD, NUM_METRICS, NormalSampler, PLAYERS, PROBE_TOTAL_BUDGET,
    SparseRow, SweepConfig, TOP_K_KITS, TargetCurveBasis, adjust_cell_with_crn_cv,
    bivariate_margin_cokriging, build_pooled_design_matrix, cell_to_metrics, cholesky_5x5,
    cokriging_update_5p, compute_hypervolume, condition_target_curve_1d,
    effective_deck_exhaustion, effective_fresh_hex, effective_goal_swap, effective_know_how,
    effective_move_steps, effective_power_use, eval_feature_sparse_avg,
    eval_feature_sparse_for_cell, eval_feature_sparse_from_base, fit_crn_control_variates,
    fit_hierarchical_ridge_from_design, fit_weighted_ridge_sparse, format_decoupled_label, pack_beta_f32, pack_cov_upper_f32,
    pack_csr_matrix, precompute_rule_base, predict_ridge_sparse, predict_ridge_target_curve_exact,
    quad_form_sparse, quantile, resolve_auto_targets, sampling_se_for_metric, score_cell_ai,
    semantic_cell_key, sherman_morrison_update, solve_monotonic_targets,
};
use crate::bayes_worker::{
    BayesTaskInput, BayesWorkerEngine, CellOutput, PendingBayesBatch, block_size_for_players,
    load_persisted_cells_readonly,
};
use crate::cqr_v3::{
    BggCqrModelV3, CqrAudienceSummaryInput, CqrEvaluationOutput, CqrTelemetryInput,
    CqrUncertaintyOptions, evaluate_cqr_ruleset, load_cqr_model_v3,
};
use crate::trainer::load_fast_net_from_checkpoint;
use anyhow::{Context, Result, anyhow};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

const COST_FACTOR: [f64; 7] = [1.0, 1.0, 1.45, 1.0, 1.0, 1.05, 1.15];
/// Initial full-skill step per player count (guaranteed >= 3 duplicate-deal blocks for every p=2..=6!).
const INIT_SKILL_STEP_N: [usize; 7] = [12, 12, 12, 12, 12, 15, 12];
/// Phase-1 `Sym` micro-scout games per cell (`Sym` is symmetric across all `p` seats in every game;
/// `3` games gives `df=2` empirical variance at 1.67x higher scout coverage/sec with zero bias!).
const SYM_SCOUT_N: usize = 3;
/// Paired-CRN `pol0` (`sims=0`) proxy games disabled (`0`): across 228,350 paired CRN deals in v10,
/// within-cell `R^2` was `0.000..0.008` (< 0.02 MFMC threshold), so `pol0` gave 0% variance
/// reduction while consuming ~10% of GPU leaves and ~78% of CPU game setups.
const POL0_PROXY_TARGET_N: usize = 0;
/// Minimum `P(gate_pass | Sym)` required before graduating a `Sym`-scouted cell to expensive `Ec/Cp/Mix`.
const SYM_SCOUT_GATE_THRESHOLD: f64 = 0.10;

/// Rounds `max_cell_n` up to the nearest exact multiple of `block_size_for_players(p)`
/// so `bayes_worker`'s duplicate-deal block-alignment invariant is ALWAYS satisfied
/// (e.g., `LLLab`'s `36g` preset aligns to `40` for 5P where `bsz = 5`).
#[inline]
const fn cap_for_players(max_cell_n: usize, p: usize) -> usize {
    let bsz = block_size_for_players(p);
    let m = if max_cell_n > bsz { max_cell_n } else { bsz };
    m.div_ceil(bsz) * bsz
}

#[inline]
fn cell_match_counts(h: &CellOutput) -> (usize, usize, usize) {
    let sym = if h.uncertainty.sym_games > 0 {
        h.uncertainty.sym_games
    } else {
        h.row.games_per_match
    };
    let ec = if h.uncertainty.ec_games > 0 {
        h.uncertainty.ec_games
    } else if h.uncertainty.sym_games == 0 {
        h.row.games_per_match
    } else {
        0
    };
    let cp = if h.uncertainty.cp_games > 0 {
        h.uncertainty.cp_games
    } else if h.uncertainty.sym_games == 0 {
        h.row.games_per_match
    } else {
        0
    };
    (sym, ec, cp)
}

#[inline]
fn cell_total_measured_games(h: &CellOutput) -> usize {
    let (sym, ec, cp) = cell_match_counts(h);
    if h.row.players == 2 {
        sym + ec + cp
    } else {
        sym + ec
    }
}

#[inline]
fn cell_has_skill_data(h: &CellOutput) -> bool {
    let (_, ec, cp) = cell_match_counts(h);
    ec > 0 && cp > 0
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
struct ConvergencePoint {
    iteration: u64,
    cumulative_games: u64,
    measured_configs: usize,
    pareto_hypervolume: f64,
    top_eb5: f64,
    top_joint5: f64,
    top_joint5_ci90: [f64; 2],
    frontier_width_mean: f64,
    timestamp: String,
}

#[derive(Debug, Clone, Default, Serialize)]
struct BggGradVec {
    turns: f64,
    sd_plus_draw: f64,
    unclamp_loss: f64,
    void_live: f64,
    ded: f64,
    max_fizzle: f64,
    dead_ends: f64,
    voids: f64,
    skill_lift: f64,
    scoring_rate: f64,
}

#[derive(Debug, Clone)]
struct PosteriorCell {
    n: usize,
    ec_n: usize,
    /// Total Phase-1 `Sym` scout games across ALL targets `t in [t_min, t_max]` on `(R, p)`.
    curve_sym_n: usize,
    /// Total full-skill `Ec/Mix` games across ALL targets `t in [t_min, t_max]` on `(R, p)`.
    curve_ec_n: usize,
    /// Maximum 1D target-curve `p_ok` across all `t in [t_min, t_max]` on `(R, p)`.
    curve_max_p_ok: f64,
    post_mean: [f64; NUM_METRICS],
    prior_pm: f64,
    point_ai: AiCellScore,
    pm_draws: Vec<f32>,
    bgg_delta_draws: Vec<f32>,
    ok_draws: Vec<u8>,
    pm_mean: f64,
    se_pm: f64,
    ci90_pm: [f64; 2],
    p_ok: f64,
}

#[inline]
fn stage3_mc_seed(config_key: &str) -> u32 {
    0x9e37_79b9u32 ^ fnv1a_32(config_key).wrapping_mul(2_654_435_761)
}

#[inline]
fn is_pruned_scout_cell(pc: &PosteriorCell) -> bool {
    pc.curve_sym_n > 0
        && pc.curve_ec_n == 0
        && pc.p_ok < SYM_SCOUT_GATE_THRESHOLD
        && pc.curve_max_p_ok < SYM_SCOUT_GATE_THRESHOLD
}

#[inline]
fn is_pruned_scout_rule(cells: &[PosteriorCell; 5], p_gate_pass: f64) -> bool {
    cells.iter().any(is_pruned_scout_cell)
        && cells.iter().all(|pc| pc.curve_ec_n == 0)
        && p_gate_pass < SYM_SCOUT_GATE_THRESHOLD
}

fn format_loop5_model_name(model_label: &str) -> String {
    let stem = model_label.strip_suffix(".laz").unwrap_or(model_label);
    if let Some(pos) = stem.rfind("-v") {
        let ver = &stem[pos + 2..];
        if !ver.is_empty() && ver.chars().all(|c| c.is_ascii_digit()) {
            return format!("v{ver} AlphaZero");
        }
    }
    format!("{stem} AlphaZero")
}

#[inline]
const fn adaptive_publish_cadence(measured_cells: usize) -> u64 {
    if measured_cells >= 160_000 {
        12
    } else if measured_cells >= 80_000 {
        10
    } else if measured_cells >= 40_000 {
        8
    } else if measured_cells >= 15_000 {
        6
    } else if measured_cells >= 2_000 {
        3
    } else {
        1
    }
}

/// Registers `SIGTERM` and `SIGINT` handlers on a dedicated OS thread with its own Tokio runtime
/// and blocks until kernel signal registration completes. Because the main exploration loop runs
/// synchronous GPU/MCTS `finish_batch` calls with no `.await` points, spawning signal handlers on
/// the main `current_thread` runtime would leave the task unpolled (`SIG_DFL` instant kill).
fn spawn_shutdown_signal_listener(stop_flag: Arc<AtomicBool>) -> Result<()> {
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<()>>(1);
    std::thread::Builder::new()
        .name("labyrinth-bayes-signal".to_owned())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err(anyhow!("signal tokio runtime: {e}")));
                    return;
                }
            };
            rt.block_on(async move {
                #[cfg(unix)]
                {
                    use tokio::signal::unix::{SignalKind, signal};
                    match (
                        signal(SignalKind::terminate()),
                        signal(SignalKind::interrupt()),
                    ) {
                        (Ok(mut sigterm), Ok(mut sigint)) => {
                            let _ = ready_tx.send(Ok(()));
                            tokio::select! {
                                _ = sigint.recv() => {
                                    eprintln!("[rust-bayes-explore] Received SIGINT; will pause cleanly after current batch.");
                                }
                                _ = sigterm.recv() => {
                                    eprintln!("[rust-bayes-explore] Received SIGTERM; will pause cleanly after current batch.");
                                }
                            }
                            stop_flag.store(true, Ordering::SeqCst);
                        }
                        (Err(e), _) | (_, Err(e)) => {
                            let _ = ready_tx.send(Err(anyhow!("register unix signal handler: {e}")));
                        }
                    }
                }
                #[cfg(not(unix))]
                {
                    let _ = ready_tx.send(Ok(()));
                    let _ = tokio::signal::ctrl_c().await;
                    eprintln!(
                        "[rust-bayes-explore] Received SIGINT; will pause cleanly after current batch."
                    );
                    stop_flag.store(true, Ordering::SeqCst);
                }
            });
        })
        .context("spawn dedicated signal listener thread")?;

    ready_rx
        .recv()
        .map_err(|_| anyhow!("signal listener thread exited before registering handlers"))?
}

#[derive(Debug, Clone)]
struct WeightedCellCandidate {
    cfg: Arc<GridConfig>,
    p: usize,
    target: i16,
    p_ok: f64,
    w_front: f64,
    w_equal: f64,
}

#[derive(Debug, Clone)]
struct TargetCurvePoint {
    target: i16,
    n: usize,
    sym_n: usize,
    ec_n: usize,
    pm: f64,
    se: f64,
    ci90: [f64; 2],
    turns: f64,
    p95: f64,
    sd_pct: f64,
    skill: f64,
    pacing: f64,
    arc: f64,
    fairness: f64,
    loss_pct: f64,
    p_ok: f64,
    bgg_delta: f64,
    joint_p: f64,
}

#[derive(Debug, Clone)]
struct RulesetTargetOpt {
    optimal: [i16; 7],
    monotonic: [i16; 7],
    at_bounds: [bool; 5],
    /// Exact 1D GP pseudo-observations at `optimal[p]` (extracted from conditioning on off-peak WAL
    /// targets of `(R, p)`) so Stage 3's `5x5` Co-Kriging never loses off-peak WAL measurements.
    gp_pseudo_obs: [[Option<(f64, f64)>; NUM_METRICS]; 5],
    distinct_targets_measured: usize,
    curve_sym_n: [usize; 5],
    curve_ec_n: [usize; 5],
    curve_max_p_ok: [f64; 5],
}

struct Stage25Scratch<'a> {
    prior_m: Vec<f64>,
    prior_v: Vec<f64>,
    post_m: Vec<f64>,
    post_v: Vec<f64>,
    pr_m: Vec<f64>,
    pr_v: Vec<f64>,
    hits_t: Vec<Option<&'a CellOutput>>,
    obs_m_t: Vec<Option<([f64; NUM_METRICS], [f64; 4])>>,
    obs_mi: Vec<(i16, f64, f64)>,
}

impl Stage25Scratch<'_> {
    fn new(n_t: usize) -> Self {
        Self {
            prior_m: vec![0.0f64; NUM_METRICS * n_t],
            prior_v: vec![0.0f64; NUM_METRICS * n_t],
            post_m: vec![0.0f64; NUM_METRICS * n_t],
            post_v: vec![0.0f64; NUM_METRICS * n_t],
            pr_m: Vec::with_capacity(n_t),
            pr_v: Vec::with_capacity(n_t),
            hits_t: vec![None; n_t],
            obs_m_t: vec![None; n_t],
            obs_mi: Vec::with_capacity(n_t),
        }
    }
}

struct Stage25Context<'a> {
    fp: &'a FeaturePlanSpec,
    hier_results: &'a [HierarchicalRidgeResult],
    crn_cv: &'a CrnControlVariateStats,
    ec_margin_aux: &'a HierarchicalRidgeResult,
    ec_margin_rho: f64,
    cp_margin_aux: &'a HierarchicalRidgeResult,
    cp_margin_rho: f64,
    target_basis: &'a TargetCurveBasis,
    bgg_grad_by_p: &'a HashMap<usize, BggGradVec>,
    measured: &'a BTreeMap<String, CellOutput>,
    measured_targets_by_rule: &'a HashMap<String, Vec<(usize, i16)>>,
    t_min: i16,
    t_max: i16,
}

fn evaluate_config_target_opt<'a>(
    ctx: &Stage25Context<'a>,
    sc: &mut Stage25Scratch<'a>,
    c: &GridConfig,
    materialize_curves: bool,
) -> (RulesetTargetOpt, Option<[Vec<TargetCurvePoint>; 5]>) {
    const STAGE25_BASE_BGG: f64 = 7.2;
    const CURVE_DRAWS: usize = 24;

    let rk = rule_only_key(&c.axes);
    let rk_hash = fnv1a_32(&rk);
    let rule_base = precompute_rule_base(ctx.fp, &c.axes);
    let n_t = ctx.target_basis.n_t;
    let rule_measured_pts = ctx.measured_targets_by_rule.get(&rk);

    let mut optimal = [0i16; 7];
    let mut at_bounds = [false; 5];
    let mut curves_vec: Vec<Vec<TargetCurvePoint>> = if materialize_curves {
        Vec::with_capacity(5)
    } else {
        Vec::new()
    };
    let mut dp_curves: [Vec<(i16, f64)>; 5] = Default::default();
    let mut gp_pseudo_obs: [[Option<(f64, f64)>; NUM_METRICS]; 5] = [[None; NUM_METRICS]; 5];
    let mut distinct_targets_measured = 0usize;
    let mut curve_sym_n = [0usize; 5];
    let mut curve_ec_n = [0usize; 5];
    let mut curve_max_p_ok = [0.0f64; 5];

    for (pi, &p) in PLAYERS.iter().enumerate() {
        let g_p = &ctx.bgg_grad_by_p[&p];
        let ref_t = (CANON_TARGET_BY_P[p].round() as i16).clamp(ctx.t_min, ctx.t_max);
        let ref_ti = (ref_t - ctx.t_min) as usize;

        sc.hits_t.fill(None);
        sc.obs_m_t.fill(None);
        let mut meas_cnt_p = 0usize;
        if let Some(pts_for_rule) = rule_measured_pts {
            for &(mp, mt) in pts_for_rule {
                if mp != p || mt < ctx.t_min || mt > ctx.t_max {
                    continue;
                }
                let ti = (mt - ctx.t_min) as usize;
                if sc.hits_t[ti].is_some() {
                    continue;
                }
                if let Some(h) = ctx.measured.get(&semantic_cell_key(&c.axes, p, mt)) {
                    let n = h.row.games_per_match;
                    let (sym_n, ec_n, _) = cell_match_counts(h);
                    if n > 0 || sym_n > 0 {
                        meas_cnt_p += 1;
                    }
                    curve_sym_n[pi] += sym_n;
                    curve_ec_n[pi] += ec_n;
                    let mut m = cell_to_metrics(&h.row, h.uncertainty.sym_games);
                    let (t_adj, t_sc) =
                        adjust_cell_with_crn_cv(m[4], &h.uncertainty, ctx.crn_cv, 0);
                    let (sd_adj, sd_sc) =
                        adjust_cell_with_crn_cv(m[7], &h.uncertainty, ctx.crn_cv, 1);
                    let (de_adj, de_sc) =
                        adjust_cell_with_crn_cv(m[20], &h.uncertainty, ctx.crn_cv, 2);
                    let (vo_adj, vo_sc) =
                        adjust_cell_with_crn_cv(m[21], &h.uncertainty, ctx.crn_cv, 3);
                    m[4] = t_adj;
                    m[7] = sd_adj;
                    m[20] = de_adj;
                    m[21] = vo_adj;
                    sc.hits_t[ti] = Some(h);
                    sc.obs_m_t[ti] = Some((m, [t_sc, sd_sc, de_sc, vo_sc]));
                }
            }
        }

        let mut ref_m = [0.0f64; NUM_METRICS];
        for mi in 0..NUM_METRICS {
            let (lo, hi) = METRIC_BOUNDS[mi];
            let fit = &ctx.hier_results[mi].per_p_fits[pi];
            let row_off = mi * n_t;
            if fit.n_obs >= 12 {
                predict_ridge_target_curve_exact(
                    fit,
                    &rule_base,
                    ctx.fp,
                    pi,
                    ctx.target_basis,
                    lo,
                    hi,
                    &mut sc.pr_m,
                    &mut sc.pr_v,
                );
            } else {
                sc.pr_m.clear();
                sc.pr_v.clear();
                let gm = ctx.hier_results[mi].grand_by_p[pi].clamp(lo, hi);
                let gv = (METRIC_BASE_PRIOR_SD[mi] * METRIC_BASE_PRIOR_SD[mi]).max(1e-8);
                sc.pr_m.resize(n_t, gm);
                sc.pr_v.resize(n_t, gv);
            }
            ref_m[mi] = sc.pr_m[ref_ti];

            if meas_cnt_p == 0 {
                sc.prior_m[row_off..row_off + n_t].copy_from_slice(&sc.pr_m);
                sc.prior_v[row_off..row_off + n_t].copy_from_slice(&sc.pr_v);
                sc.post_m[row_off..row_off + n_t].copy_from_slice(&sc.pr_m);
                sc.post_v[row_off..row_off + n_t].copy_from_slice(&sc.pr_v);
                continue;
            }

            sc.obs_mi.clear();
            for ti in 0..n_t {
                if let (Some(h), Some((om, se_scales))) = (sc.hits_t[ti], sc.obs_m_t[ti]) {
                    let t = ctx.t_min + (ti as i16);
                    let mut se = sampling_se_for_metric(mi, &h.uncertainty, p);
                    if se.is_finite() {
                        if let Some(ch) = match mi {
                            4 => Some(0),
                            7 => Some(1),
                            20 => Some(2),
                            21 => Some(3),
                            _ => None,
                        } {
                            se = (se * se_scales[ch]).max(1e-4);
                        }
                        let mut obs_val = om[mi];
                        let mut obs_v = (se * se).max(1e-8);
                        if (mi == 0 && ctx.ec_margin_rho > 0.15)
                            || (mi == 1 && ctx.cp_margin_rho > 0.15)
                        {
                            let (aux_res, rho_prior, m_opt, m_se_opt, blocks, emp_corr) = if mi == 0
                            {
                                (
                                    ctx.ec_margin_aux,
                                    ctx.ec_margin_rho,
                                    h.uncertainty.ec_margin_mean,
                                    h.uncertainty.ec_margin_se,
                                    h.uncertainty.ec_block_count,
                                    h.uncertainty.ec_gap_margin_corr,
                                )
                            } else {
                                (
                                    ctx.cp_margin_aux,
                                    ctx.cp_margin_rho,
                                    h.uncertainty.cp_margin_mean,
                                    h.uncertainty.cp_margin_se,
                                    h.uncertainty.cp_block_count,
                                    h.uncertainty.cp_gap_margin_corr,
                                )
                            };
                            if let Some(mv) = m_opt
                                && mv.is_finite()
                                && blocks >= 1
                            {
                                let row_ti =
                                    eval_feature_sparse_from_base(ctx.fp, &rule_base, p, t);
                                let (mu_m, var_m) =
                                    predict_ridge_sparse(&aux_res.per_p_fits[pi], &row_ti);
                                let se_m = crate::bayes_surrogate::empirical_bayes_block_se(
                                    m_se_opt, blocks, 0.28, 0.01,
                                );
                                let rho_obs = if let Some(r_emp) = emp_corr
                                    && r_emp.is_finite()
                                {
                                    let shrink = (blocks as f64) / ((blocks as f64) + 6.0);
                                    (shrink * r_emp.clamp(0.0, 0.95) + (1.0 - shrink) * 0.82)
                                        .clamp(0.0, 0.95)
                                } else {
                                    0.82
                                };
                                let pm_clamped = sc.pr_m[ti];
                                let pv_clamped = sc.pr_v[ti];
                                let (pg, pvg) = bivariate_margin_cokriging(
                                    pm_clamped,
                                    pv_clamped,
                                    mu_m,
                                    var_m,
                                    rho_prior,
                                    obs_val,
                                    obs_v,
                                    mv,
                                    se_m * se_m,
                                    rho_obs,
                                );
                                let prec_prior = 1.0 / pv_clamped;
                                let prec_post = 1.0 / pvg.max(1e-8);
                                let raw_prec_eff = prec_post - prec_prior;
                                if raw_prec_eff > (1.0 / obs_v) + 1e-12 {
                                    obs_val = (prec_post * pg - prec_prior * pm_clamped)
                                        / raw_prec_eff;
                                    obs_v = 1.0 / raw_prec_eff;
                                }
                            }
                        }
                        sc.obs_mi.push((t, obs_val, obs_v));
                    }
                }
            }
            let (pm_c, pv_c) =
                condition_target_curve_1d(ctx.t_min, &sc.pr_m, &sc.pr_v, fit.tau2, &sc.obs_mi);
            sc.prior_m[row_off..row_off + n_t].copy_from_slice(&sc.pr_m);
            sc.prior_v[row_off..row_off + n_t].copy_from_slice(&sc.pr_v);
            sc.post_m[row_off..row_off + n_t].copy_from_slice(&pm_c);
            sc.post_v[row_off..row_off + n_t].copy_from_slice(&pv_c);
        }

        // Pre-sample `CURVE_DRAWS = 24` CRN standard-normal vectors ONCE per `(rk, pi)`
        // (never `ci` or `t`) so adjacent integer targets share smooth correlated noise!
        let crn_seed = 0x517c_c1b7u32
            ^ rk_hash.wrapping_mul(2_654_435_761)
            ^ ((pi as u32).wrapping_mul(0x85eb_ca6b));
        let mut rn = NormalSampler::new(crn_seed);
        let mut z_draws = [[0.0f64; NUM_METRICS]; CURVE_DRAWS];
        for draw in &mut z_draws {
            for z in draw.iter_mut() {
                *z = rn.sample();
            }
        }

        let mut pts = if materialize_curves {
            Vec::with_capacity(n_t)
        } else {
            Vec::new()
        };
        let mut best_t = ref_t;
        let mut best_u = f64::NEG_INFINITY;
        let base_bgg = STAGE25_BASE_BGG;

        for ti in 0..n_t {
            let t = ctx.t_min + (ti as i16);
            let mut post_m = [0.0f64; NUM_METRICS];
            let mut post_sd = [0.0f64; NUM_METRICS];
            for mi in 0..NUM_METRICS {
                let (lo, hi) = METRIC_BOUNDS[mi];
                let idx = mi * n_t + ti;
                post_m[mi] = sc.post_m[idx].clamp(lo, hi);
                post_sd[mi] = sc.post_v[idx].max(1e-8).sqrt();
            }

            let mut pms = [0.0f64; CURVE_DRAWS];
            let mut pm_sum = 0.0f64;
            let mut ok_cnt = 0usize;
            for (di, z_vec) in z_draws.iter().enumerate() {
                let mut tmp = post_m;
                for mi in 0..NUM_METRICS {
                    let (lo, hi) = METRIC_BOUNDS[mi];
                    tmp[mi] = (post_m[mi] + post_sd[mi] * z_vec[mi]).clamp(lo, hi);
                }
                let sc_ai = score_cell_ai(&tmp, p);
                pms[di] = sc_ai.pm;
                pm_sum += sc_ai.pm;
                if sc_ai.ok {
                    ok_cnt += 1;
                }
            }
            let pm_mean = pm_sum / (CURVE_DRAWS as f64);
            let p_ok = (ok_cnt as f64) / (CURVE_DRAWS as f64);
            if p_ok > curve_max_p_ok[pi] {
                curve_max_p_ok[pi] = p_ok;
            }

            let d_lift = 0.5 * (post_m[0] - ref_m[0]) + 0.5 * (post_m[1] - ref_m[1]);
            let bgg_delta = g_p.turns * (post_m[4] - ref_m[4])
                + g_p.sd_plus_draw * (post_m[7] - ref_m[7])
                + g_p.unclamp_loss * (post_m[12] - ref_m[12])
                + g_p.void_live * (post_m[18] - ref_m[18])
                + g_p.ded * (post_m[19] - ref_m[19])
                + g_p.max_fizzle * (post_m[16] - ref_m[16])
                + g_p.dead_ends * (post_m[20] - ref_m[20])
                + g_p.voids * (post_m[21] - ref_m[21])
                + g_p.skill_lift * d_lift
                + g_p.scoring_rate * (post_m[13] - ref_m[13]);
            // `g_p` is `d(Coalition)/d(x_p)` (already containing the 1/5 slice weight).
            // Global `Joint5` is `0.55 * (1/5 sum pm_p) + 0.45 * 20 * (base_bgg - 3 + sum bgg_delta_p)`,
            // so `5 * d(Joint5)/d(T_p) = 0.55 * d(pm_p) + 0.45 * 20 * (5 * bgg_delta_p)`!
            let bgg_local = (base_bgg + 5.0 * bgg_delta).clamp(3.0, 9.5);
            let bgg_norm = ((bgg_local - 3.0) * 20.0).clamp(0.0, 100.0);
            let joint_p = 0.55 * pm_mean + 0.45 * bgg_norm;

            let gate_pen = if p_ok < 0.5 {
                25.0 * (0.5 - p_ok)
            } else {
                0.0
            };
            let utility = joint_p - gate_pen;
            dp_curves[pi].push((t, utility));
            let better = utility > best_u + 1e-9
                || ((utility - best_u).abs() <= 1e-9
                    && (t - ref_t).abs() < (best_t - ref_t).abs());
            if better {
                best_u = utility;
                best_t = t;
            }

            if materialize_curves {
                let hit = sc.hits_t[ti];
                let n = hit.map_or(0, |h| h.row.games_per_match);
                let (sym_n, ec_n, _) = hit.map_or((0, 0, 0), cell_match_counts);
                let point_ai = score_cell_ai(&post_m, p);
                pms.sort_by(f64::total_cmp);
                let pm_var = pms
                    .iter()
                    .map(|&x| (x - pm_mean).powi(2))
                    .sum::<f64>()
                    / ((CURVE_DRAWS - 1) as f64);
                let se_pm = pm_var.sqrt();
                pts.push(TargetCurvePoint {
                    target: t,
                    n,
                    sym_n,
                    ec_n,
                    pm: pm_mean,
                    se: se_pm,
                    ci90: [quantile(&pms, 0.05), quantile(&pms, 0.95)],
                    turns: post_m[4],
                    p95: post_m[5],
                    sd_pct: post_m[7] * 100.0,
                    skill: point_ai.sk,
                    pacing: point_ai.pc,
                    arc: point_ai.ar,
                    fairness: point_ai.fr,
                    loss_pct: post_m[12] * 100.0,
                    p_ok,
                    bgg_delta,
                    joint_p,
                });
            }
        }

        // Extract exact 1D GP pseudo-observation at `best_t` UNCONDITIONALLY whenever
        // `meas_cnt_p > 0`! This preserves ALL off-peak WAL measurements (including full-skill
        // games at `t != best_t` even when `best_t` itself only has a 3-game Sym scout) and
        // already folds in CRN CV + bivariate margin Co-Kriging without double-counting!
        let opt_ti = (best_t - ctx.t_min) as usize;
        if meas_cnt_p > 0 {
            for (mi, slot) in gp_pseudo_obs[pi].iter_mut().enumerate() {
                let idx = mi * n_t + opt_ti;
                let prec_prior = 1.0 / sc.prior_v[idx].max(1e-8);
                let prec_post = 1.0 / sc.post_v[idx].max(1e-8);
                let prec_eff = prec_post - prec_prior;
                if prec_eff > 1e-9 {
                    let obs_eff =
                        (prec_post * sc.post_m[idx] - prec_prior * sc.prior_m[idx]) / prec_eff;
                    if obs_eff.is_finite() {
                        *slot = Some((obs_eff, 1.0 / prec_eff));
                    }
                }
            }
        }

        distinct_targets_measured = distinct_targets_measured.max(meas_cnt_p);
        optimal[p] = best_t;
        at_bounds[pi] = best_t == ctx.t_min || best_t == ctx.t_max;
        if materialize_curves {
            curves_vec.push(pts);
        }
    }

    let monotonic = solve_monotonic_targets(&dp_curves);
    let curves_opt = if materialize_curves {
        let arr: [Vec<TargetCurvePoint>; 5] = match curves_vec.try_into() {
            Ok(a) => a,
            Err(_) => unreachable!("5 player counts"),
        };
        Some(arr)
    } else {
        None
    };

    (
        RulesetTargetOpt {
            optimal,
            monotonic,
            at_bounds,
            gp_pseudo_obs,
            distinct_targets_measured,
            curve_sym_n,
            curve_ec_n,
            curve_max_p_ok,
        },
        curves_opt,
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PriorityRequestFile {
    #[serde(default = "default_priority_version")]
    version: u32,
    #[serde(default)]
    requests: Vec<PriorityRequest>,
}

const fn default_priority_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PriorityRequest {
    id: String,
    axes: crate::v7_lab::V7Axes,
    players: usize,
    target: i16,
    #[serde(default = "default_priority_min_games")]
    min_games: usize,
    #[serde(default)]
    requested_at: String,
}

const fn default_priority_min_games() -> usize {
    16
}

fn load_priority_requests(path: &Path) -> Vec<PriorityRequest> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<PriorityRequestFile>(&text).map_or_default(|f| f.requests)
}

fn has_pending_priority_requests(
    path: &Path,
    measured: &BTreeMap<String, CellOutput>,
    max_cap: usize,
) -> bool {
    let prio_cap = max_cap.clamp(120, 360);
    load_priority_requests(path).into_iter().any(|req| {
        let p = req.players.clamp(2, 6);
        let target = req.target.clamp(3, 50);
        let sk = semantic_cell_key(&req.axes, p, target);
        let (_, cur_ec, _) = measured.get(&sk).map_or((0, 0, 0), cell_match_counts);
        cur_ec < req.min_games.clamp(4, prio_cap)
    })
}

fn prune_fulfilled_priority_requests(
    path: &Path,
    measured: &BTreeMap<String, CellOutput>,
    max_cap: usize,
) {
    if !path.exists() {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(mut file) = serde_json::from_str::<PriorityRequestFile>(&text) else {
        return;
    };
    let prio_cap = max_cap.clamp(120, 360);
    let before = file.requests.len();
    file.requests.retain(|req| {
        let p = req.players.clamp(2, 6);
        let target = req.target.clamp(3, 50);
        let sk = semantic_cell_key(&req.axes, p, target);
        let (_, cur_ec, _) = measured.get(&sk).map_or((0, 0, 0), cell_match_counts);
        cur_ec < req.min_games.clamp(4, prio_cap)
    });
    if file.requests.len() != before
        && let Ok(val) = serde_json::to_value(&file)
    {
        let _ = atomic_write_json_value(path, &val);
    }
}

use lablife_core::fnv1a_32;

fn rule_only_key(ax: &crate::v7_lab::V7Axes) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        ax.board,
        ax.turn_order,
        ax.hazards,
        ax.void_rule,
        ax.hazard_move,
        ax.luck,
        ax.sanctuary_slot,
        ax.sanctuary_mode,
        ax.command,
        effective_know_how(&ax.sanctuary_slot, &ax.know_how_override),
        effective_deck_exhaustion(&ax.deck_exhaustion),
        effective_move_steps(&ax.move_steps),
        effective_power_use(&ax.power_use),
        effective_fresh_hex(&ax.fresh_hex),
        effective_goal_swap(&ax.void_rule, &ax.goal_swap),
    )
}

struct CfgStat {
    ci: usize,
    j_mean: f64,
    j_sd: f64,
    j_ci90: [f64; 2],
    j_ci95: [f64; 2],
    ai_mean: f64,
    prior_ai_mean: f64,
    ai_se: f64,
    ai_ci90: [f64; 2],
    ai_ci95: [f64; 2],
    bgg_ci90: [f64; 2],
    p_gate_pass: f64,
    p_pareto: f64,
    p_top_k: f64,
    min_cell_n: usize,
    max_cell_n: usize,
    total_cell_games: usize,
    rule_has_wal_games: bool,
    rule_total_games: usize,
    next_target_p: usize,
}

type JointDrawTuple = (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u8>);

struct SnapshotPlan {
    is_lazy_mode: bool,
    feature_plan: FeaturePlanSpec,
    frontier_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    measured_equal_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    all_exact_by_board: HashMap<BoardId, Vec<WeightedCellCandidate>>,
    unmeas_board_count: HashMap<BoardId, usize>,
    u_eff_by_board: HashMap<BoardId, usize>,
    avg_unmeas_equal_w: HashMap<BoardId, f64>,
    measured_keys_by_board: HashMap<BoardId, HashSet<String>>,
    /// Base `dim x dim` parameter covariance from the hierarchical surrogate for Sherman-Morrison
    /// D-optimal equalization (`x^T Cov_eff x / cost_p`).
    d_opt_cov: Vec<f64>,
    d_opt_dim: usize,
    /// Per-player-count turns surrogate weights (`beta`) so Lazy D-optimal scouting selects each
    /// unmeasured config's own rule-aware target (`turns_hat ~= 46`) instead of fixed canonical `[24,20,18,16,15]`.
    turns_beta_by_p: [Vec<f64>; 5],
    turns_n_obs: usize,
    has_any_eligible: bool,
}

#[inline]
fn round_n(x: f64, mult: f64) -> f64 {
    (x * mult).round() / mult
}

fn to_telemetry_slice(p: usize, raw_m: &[f64; NUM_METRICS]) -> PlayerCountTelemetrySlice {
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

struct SurrogateStageOutput {
    crn_cv: CrnControlVariateStats,
    hier_results: Vec<HierarchicalRidgeResult>,
    ec_margin_aux: HierarchicalRidgeResult,
    ec_margin_rho: f64,
    cp_margin_aux: HierarchicalRidgeResult,
    cp_margin_rho: f64,
}

/// Pure Stage 2 surrogate fit: fits CRN control variates, all 22 two-regime hierarchical
/// ridge models across the full WAL, and auxiliary continuous score-margin co-kriging models.
fn fit_surrogate_stage(
    measured: &BTreeMap<String, CellOutput>,
    fp: &FeaturePlanSpec,
) -> SurrogateStageOutput {
    let all_wal_cells: Vec<&CellOutput> = measured
        .values()
        .filter(|h| h.uncertainty.sym_games > 0 || h.row.games_per_match > 0)
        .collect();
    let crn_cv = fit_crn_control_variates(&all_wal_cells);

    let wal_feats: Vec<(String, SparseRow, [f64; NUM_METRICS], [f64; 4])> = all_wal_cells
        .par_iter()
        .map(|h| {
            let p = h.row.players.clamp(2, 6);
            let ax = &h.row.axes;
            let cfg_key = rule_only_key(ax);
            let sp = eval_feature_sparse_for_cell(fp, ax, p, h.row.target);
            let mut m = cell_to_metrics(&h.row, h.uncertainty.sym_games);
            let (t_adj, t_sc) =
                adjust_cell_with_crn_cv(m[MetricId::Turns.index()], &h.uncertainty, &crn_cv, 0);
            let (sd_adj, sd_sc) =
                adjust_cell_with_crn_cv(m[MetricId::SdPlusDraw.index()], &h.uncertainty, &crn_cv, 1);
            let (de_adj, de_sc) =
                adjust_cell_with_crn_cv(m[MetricId::DeadEnds.index()], &h.uncertainty, &crn_cv, 2);
            let (vo_adj, vo_sc) =
                adjust_cell_with_crn_cv(m[MetricId::Voids.index()], &h.uncertainty, &crn_cv, 3);
            m[MetricId::Turns.index()] = t_adj;
            m[MetricId::SdPlusDraw.index()] = sd_adj;
            m[MetricId::DeadEnds.index()] = de_adj;
            m[MetricId::Voids.index()] = vo_adj;
            (cfg_key, sp, m, [t_sc, sd_sc, de_sc, vo_sc])
        })
        .collect();

    let design_rows: Vec<(String, SparseRow, usize)> = all_wal_cells
        .iter()
        .zip(wal_feats.iter())
        .map(|(h, (cfg_key, sp, _, _))| (cfg_key.clone(), sp.clone(), h.row.players.clamp(2, 6)))
        .collect();
    let pooled_design = build_pooled_design_matrix(&design_rows, fp);

    let hier_results: Vec<HierarchicalRidgeResult> = MetricId::ALL
        .into_par_iter()
        .map(|metric| {
            let mi = metric.index();
            let mut r_idx: Vec<usize> = Vec::with_capacity(all_wal_cells.len());
            let mut ys: Vec<f64> = Vec::with_capacity(all_wal_cells.len());
            let mut ses: Vec<f64> = Vec::with_capacity(all_wal_cells.len());
            for (i, h) in all_wal_cells.iter().enumerate() {
                let p = h.row.players.clamp(2, 6);
                let mut se = sampling_se_for_metric(mi, &h.uncertainty, p);
                if !se.is_finite() {
                    continue;
                }
                let cv_ch = match metric {
                    MetricId::Turns => Some(0),
                    MetricId::SdPlusDraw => Some(1),
                    MetricId::DeadEnds => Some(2),
                    MetricId::Voids => Some(3),
                    MetricId::ExpMinusClb
                    | MetricId::ClbMinusPol
                    | MetricId::Kl
                    | MetricId::QSpread
                    | MetricId::P95
                    | MetricId::Cv
                    | MetricId::LateLc
                    | MetricId::Close2nd
                    | MetricId::MidLift
                    | MetricId::RuMargin
                    | MetricId::UnclampLoss
                    | MetricId::ScoringRate
                    | MetricId::SeatSkewExcess
                    | MetricId::MinHp
                    | MetricId::MaxFizzle
                    | MetricId::BtSpread
                    | MetricId::VoidLive
                    | MetricId::Ded => None,
                };
                if let Some(ch) = cv_ch {
                    se = (se * wal_feats[i].3[ch]).max(1e-4);
                }
                r_idx.push(i);
                ys.push(wal_feats[i].2[mi]);
                ses.push(se);
            }
            fit_hierarchical_ridge_from_design(
                &pooled_design,
                &r_idx,
                &ys,
                &ses,
                fp,
                metric.prior_sd(),
                metric.default_val(),
            )
        })
        .collect();

    let fit_margin_aux = |is_ec: bool| -> (HierarchicalRidgeResult, f64) {
        let gap_mi = if is_ec {
            MetricId::ExpMinusClb.index()
        } else {
            MetricId::ClbMinusPol.index()
        };
        let mut r_idx: Vec<usize> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        let mut ses: Vec<f64> = Vec::new();
        let mut sum_gm = 0.0;
        let mut sum_gg = 0.0;
        let mut sum_mm = 0.0;
        let mut pair_cnt = 0usize;
        for (i, h) in all_wal_cells.iter().enumerate() {
            let (m_opt, m_se_opt) = if is_ec {
                (h.uncertainty.ec_margin_mean, h.uncertainty.ec_margin_se)
            } else {
                (h.uncertainty.cp_margin_mean, h.uncertainty.cp_margin_se)
            };
            if let Some(mv) = m_opt
                && mv.is_finite()
            {
                let blocks = if is_ec {
                    h.uncertainty.ec_block_count
                } else {
                    h.uncertainty.cp_block_count
                };
                let se = crate::bayes_surrogate::empirical_bayes_block_se(
                    m_se_opt,
                    blocks.max(1),
                    0.28,
                    0.01,
                );
                r_idx.push(i);
                ys.push(mv);
                ses.push(se);
            }
        }
        let aux = fit_hierarchical_ridge_from_design(
            &pooled_design,
            &r_idx,
            &ys,
            &ses,
            fp,
            0.25,
            0.0,
        );
        if r_idx.len() >= 12 {
            let mut obs_gm_sum = 0.0;
            let mut obs_gg_sum = 0.0;
            let mut obs_mm_sum = 0.0;
            for (i, h) in all_wal_cells.iter().enumerate() {
                let p = h.row.players.clamp(2, 6);
                let pi = p - 2;
                let (m_opt, m_se_opt, blocks, emp_corr) = if is_ec {
                    (
                        h.uncertainty.ec_margin_mean,
                        h.uncertainty.ec_margin_se,
                        h.uncertainty.ec_block_count,
                        h.uncertainty.ec_gap_margin_corr,
                    )
                } else {
                    (
                        h.uncertainty.cp_margin_mean,
                        h.uncertainty.cp_margin_se,
                        h.uncertainty.cp_block_count,
                        h.uncertainty.cp_gap_margin_corr,
                    )
                };
                let g_se = sampling_se_for_metric(gap_mi, &h.uncertainty, p);
                if let Some(mv) = m_opt
                    && mv.is_finite()
                    && g_se.is_finite()
                {
                    let m_se = crate::bayes_surrogate::empirical_bayes_block_se(
                        m_se_opt,
                        blocks.max(1),
                        0.28,
                        0.01,
                    );
                    let rho_obs = if let Some(r_emp) = emp_corr
                        && r_emp.is_finite()
                    {
                        let b_f = blocks.max(1) as f64;
                        let shrink = b_f / (b_f + 6.0);
                        (shrink * r_emp.clamp(0.0, 0.95) + (1.0 - shrink) * 0.82)
                            .clamp(0.0, 0.95)
                    } else {
                        0.82
                    };
                    let (pred_g, _) =
                        predict_ridge_sparse(&hier_results[gap_mi].per_p_fits[pi], &wal_feats[i].1);
                    let (pred_m, _) = predict_ridge_sparse(&aux.per_p_fits[pi], &wal_feats[i].1);
                    let rg = wal_feats[i].2[gap_mi] - pred_g;
                    let rm = mv - pred_m;
                    sum_gm += rg * rm;
                    sum_gg += rg * rg;
                    sum_mm += rm * rm;
                    obs_gm_sum += rho_obs * g_se * m_se;
                    obs_gg_sum += g_se * g_se;
                    obs_mm_sum += m_se * m_se;
                    pair_cnt += 1;
                }
            }
            sum_gm = (sum_gm - obs_gm_sum).max(0.0);
            sum_gg = (sum_gg - obs_gg_sum).max(0.0);
            sum_mm = (sum_mm - obs_mm_sum).max(0.0);
        }
        let rho = if pair_cnt >= 12 && sum_gg > 1e-8 && sum_mm > 1e-8 {
            let raw_r = (sum_gm / (sum_gg * sum_mm).sqrt()).clamp(0.0, 0.92);
            let shrink = (pair_cnt as f64) / ((pair_cnt as f64) + 16.0);
            shrink * raw_r
        } else {
            0.0
        };
        (aux, rho)
    };
    let (ec_margin_aux, ec_margin_rho) = fit_margin_aux(true);
    let (cp_margin_aux, cp_margin_rho) = fit_margin_aux(false);
    SurrogateStageOutput {
        crn_cv,
        hier_results,
        ec_margin_aux,
        ec_margin_rho,
        cp_margin_aux,
        cp_margin_rho,
    }
}

fn atomic_write_json_value(out_path: &Path, val: &serde_json::Value) -> Result<()> {
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = out_path.with_extension(format!("tmp.{}", std::process::id()));
    let body = serde_json::to_string(val)?;
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, out_path)?;
    if let Some(parent) = out_path.parent()
        && let Ok(dir) = std::fs::File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn load_sweep_config_with_mtime(path: &Path) -> Result<(SweepConfig, Option<SystemTime>)> {
    let meta = std::fs::metadata(path)
        .with_context(|| format!("stat sweep-config at {}", path.display()))?;
    let mtime = meta.modified().ok();
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("read sweep-config at {}", path.display()))?;
    let cfg: SweepConfig = serde_json::from_str(&raw)
        .with_context(|| format!("parse sweep-config JSON at {}", path.display()))?;
    Ok((cfg, mtime))
}

fn discover_and_load_cqr_model(cohorts_path: &Path) -> Result<Option<Arc<BggCqrModelV3>>> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(parent) = cohorts_path.parent() {
        candidates.push(parent.join("bgg-cqr-runtime-model.json"));
    }
    candidates.push(PathBuf::from("data/audience/bgg-cqr-runtime-model.json"));
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/audience/bgg-cqr-runtime-model.json"),
    );
    for path in candidates {
        if path.exists() {
            let model = load_cqr_model_v3(&path)?;
            eprintln!(
                "[rust-bayes-explore] Loaded BGG CQR v3 runtime model from {} (v{}, hash={})",
                path.display(),
                model.version,
                model.feature_spec_hash
            );
            return Ok(Some(Arc::new(model)));
        }
    }
    Ok(None)
}

fn eval_bgg_from_anchor_metrics(
    cfg: &GridConfig,
    metrics_5: &[[f64; NUM_METRICS]; 5],
    deck: &AvatarCohortDeck,
    cqr_model: Option<&BggCqrModelV3>,
) -> Result<f64> {
    let slices: Vec<PlayerCountTelemetrySlice> = PLAYERS
        .iter()
        .enumerate()
        .map(|(pi, &p)| to_telemetry_slice(p, &metrics_5[pi]))
        .collect();
    let aud = evaluate_single_permutation(
        &AudienceInput {
            permutation_id: "anchor",
            label: "anchor",
            ruleset: &cfg.ruleset,
            slices: &slices,
        },
        deck,
    );
    if let Some(model) = cqr_model {
        let mut sk_s = 0.0;
        let mut pc_s = 0.0;
        let mut ar_s = 0.0;
        let mut fr_s = 0.0;
        let mut tr_s = 0.0;
        let mut p95_m = 0.0f64;
        let mut sd_s = 0.0;
        let mut ls_s = 0.0;
        let mut de_s = 0.0;
        let mut vl_s = 0.0;
        let mut sr_s = 0.0;
        for (pi, &p) in PLAYERS.iter().enumerate() {
            let m = &metrics_5[pi];
            let sc = score_cell_ai(m, p);
            sk_s += sc.sk;
            pc_s += sc.pc;
            ar_s += sc.ar;
            fr_s += sc.fr;
            tr_s += m[MetricId::Turns.index()];
            p95_m = p95_m.max(m[MetricId::P95.index()]);
            sd_s += m[MetricId::SdPlusDraw.index()];
            ls_s += m[MetricId::UnclampLoss.index()];
            de_s += m[MetricId::Ded.index()];
            vl_s += m[MetricId::VoidLive.index()];
            sr_s += m[MetricId::ScoringRate.index()];
        }
        let ai_in = CqrTelemetryInput {
            skill: sk_s / 5.0,
            pacing: pc_s / 5.0,
            arc: ar_s / 5.0,
            fairness: fr_s / 5.0,
            turns: tr_s / 5.0,
            p95: p95_m,
            sd_pct: (sd_s / 5.0) * 100.0,
            loss_pct: (ls_s / 5.0) * 100.0,
            ded: de_s / 5.0,
            vl: vl_s / 5.0,
            avg_n: 36.0,
            scoring_rate: Some(sr_s / 5.0),
        };
        let aud_in = CqrAudienceSummaryInput {
            loss_aversion: aud.loss_aversion,
            teach_min: Some(aud.teach_min),
            play_time_min: Some(aud.play_time_min_exact),
        };
        let res = evaluate_cqr_ruleset(model, &cfg.axes, &ai_in, &aud_in, None)
            .with_context(|| format!("fail-loud CQR v3 anchor evaluation for config '{}'", cfg.key))?;
        return Ok(res.raw_mean_bgg);
    }
    Ok(aud.coalition)
}

fn compute_bgg_gradients(
    space: &CartesianSpace,
    deck: &AvatarCohortDeck,
    cqr_model: Option<&BggCqrModelV3>,
) -> Result<HashMap<usize, BggGradVec>> {
    // Average central-difference BGG gradients over up to 5 evenly-spaced representative configs
    // directly on the active CQR v3 objective (falling back to legacy coalition only if absent).
    let n_anchors = space.per_board_total.clamp(1, 5);
    let anchors: Vec<GridConfig> = (0..n_anchors)
        .map(|k| {
            let idx = if n_anchors <= 1 {
                0
            } else {
                (k * (space.per_board_total - 1)) / (n_anchors - 1)
            };
            space.decode_index(space.boards[0], idx)
        })
        .collect();
    let anchor_metrics: [[f64; NUM_METRICS]; 5] = std::array::from_fn(|pi| {
        let p = PLAYERS[pi];
        let turns = match p {
            2 => 40.0,
            3 => 42.0,
            4 => 44.0,
            5 => 46.0,
            _ => 48.0,
        };
        let mut m = [0.0f64; NUM_METRICS];
        m[MetricId::ExpMinusClb.index()] = 0.50;
        m[MetricId::ClbMinusPol.index()] = 0.55;
        m[MetricId::Kl.index()] = 0.25;
        m[MetricId::QSpread.index()] = 0.08;
        m[MetricId::Turns.index()] = turns;
        m[MetricId::P95.index()] = turns + 18.0;
        m[MetricId::Cv.index()] = 0.22;
        m[MetricId::SdPlusDraw.index()] = 0.045;
        m[MetricId::LateLc.index()] = 2.6;
        m[MetricId::Close2nd.index()] = 0.55;
        m[MetricId::MidLift.index()] = 1.0 + 0.45 * ((p - 1) as f64);
        m[MetricId::RuMargin.index()] = 0.16;
        m[MetricId::UnclampLoss.index()] = 0.09;
        m[MetricId::ScoringRate.index()] = 0.45;
        m[MetricId::SeatSkewExcess.index()] = 0.02;
        m[MetricId::MinHp.index()] = 0.35;
        m[MetricId::MaxFizzle.index()] = 0.03;
        m[MetricId::BtSpread.index()] = 1.4;
        m[MetricId::VoidLive.index()] = 0.75;
        m[MetricId::Ded.index()] = 0.20;
        m[MetricId::DeadEnds.index()] = 1.6;
        m[MetricId::Voids.index()] = 2.2;
        m
    });

    let mut out = HashMap::new();
    let inv_n = 1.0 / (anchors.len() as f64);
    for (pi, &p) in PLAYERS.iter().enumerate() {
        let eval_central = |delta: f64, mut_fn: fn(&mut [f64; NUM_METRICS], f64)| -> Result<f64> {
            let mut pert_hi = anchor_metrics;
            mut_fn(&mut pert_hi[pi], delta);
            let mut pert_lo = anchor_metrics;
            mut_fn(&mut pert_lo[pi], -delta);
            let mut sum = 0.0;
            for cfg in &anchors {
                let s_hi = eval_bgg_from_anchor_metrics(cfg, &pert_hi, deck, cqr_model)?;
                let s_lo = eval_bgg_from_anchor_metrics(cfg, &pert_lo, deck, cqr_model)?;
                sum += (s_hi - s_lo) / (2.0 * delta);
            }
            Ok(sum * inv_n)
        };

        out.insert(
            p,
            BggGradVec {
                turns: eval_central(4.0, |m, d| {
                    m[MetricId::Turns.index()] = (m[MetricId::Turns.index()] + d).max(12.0);
                    m[MetricId::P95.index()] = (m[MetricId::P95.index()] + d * 1.2).max(18.0);
                })?,
                sd_plus_draw: eval_central(0.03, |m, d| {
                    m[MetricId::SdPlusDraw.index()] =
                        (m[MetricId::SdPlusDraw.index()] + d).clamp(0.0, 1.0);
                })?,
                unclamp_loss: eval_central(0.03, |m, d| {
                    m[MetricId::UnclampLoss.index()] =
                        (m[MetricId::UnclampLoss.index()] + d).clamp(0.0, 1.0);
                })?,
                void_live: eval_central(0.30, |m, d| {
                    m[MetricId::VoidLive.index()] = (m[MetricId::VoidLive.index()] + d).max(0.0);
                })?,
                ded: eval_central(0.15, |m, d| {
                    m[MetricId::Ded.index()] = (m[MetricId::Ded.index()] + d).max(0.0);
                })?,
                max_fizzle: eval_central(0.02, |m, d| {
                    m[MetricId::MaxFizzle.index()] =
                        (m[MetricId::MaxFizzle.index()] + d).clamp(0.0, 1.0);
                })?,
                dead_ends: eval_central(0.5, |m, d| {
                    m[MetricId::DeadEnds.index()] = (m[MetricId::DeadEnds.index()] + d).max(0.0);
                })?,
                voids: eval_central(0.5, |m, d| {
                    m[MetricId::Voids.index()] = (m[MetricId::Voids.index()] + d).max(0.0);
                })?,
                skill_lift: eval_central(0.06, |m, d| {
                    m[MetricId::ExpMinusClb.index()] =
                        (m[MetricId::ExpMinusClb.index()] + d).clamp(-0.5, 1.0);
                    m[MetricId::ClbMinusPol.index()] =
                        (m[MetricId::ClbMinusPol.index()] + d).clamp(-0.5, 1.0);
                })?,
                scoring_rate: eval_central(0.06, |m, d| {
                    m[MetricId::ScoringRate.index()] =
                        (m[MetricId::ScoringRate.index()] + d).clamp(0.0, 1.0);
                })?,
            },
        );
    }
    Ok(out)
}

struct PubRequest {
    status: &'static str,
    sweep_cfg: SweepConfig,
    space: CartesianSpace,
    board_weights: HashMap<BoardId, f64>,
    delta_cells: Vec<CellOutput>,
    iteration: u64,
    total_games: u64,
    total_leaves: u64,
    last_evals_per_sec: f64,
    last_games_per_sec: f64,
    last_batch_summary: String,
    last_config_warning: Option<String>,
}

enum PubCmd {
    Publish(Box<PubRequest>),
    Shutdown,
}

#[allow(clippy::too_many_lines)]
pub fn run_bayes_explore(cfg: &BayesExploreCliConfig) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("build tokio current_thread runtime")?;
    rt.block_on(run_bayes_explore_async(cfg))
}

#[allow(clippy::too_many_lines)]
async fn run_bayes_explore_async(cfg: &BayesExploreCliConfig) -> Result<()> {
    let deck_raw = std::fs::read_to_string(&cfg.cohorts_path)
        .with_context(|| format!("read avatar cohorts from {}", cfg.cohorts_path.display()))?;
    let cohort_deck: AvatarCohortDeck =
        serde_json::from_str(&deck_raw).context("parse avatar-cohorts.json")?;
    let cohort_ids: Vec<String> = cohort_deck
        .cohorts
        .iter()
        .map(|c| c.cohort_id.clone())
        .collect();

    let (mut sweep_cfg, mut sweep_mtime) = load_sweep_config_with_mtime(&cfg.sweep_config_path)?;
    let mut space = CartesianSpace::from_sweep_config(sweep_cfg.clone()).map_err(|e| anyhow!(e))?;
    let mut board_weights = space.board_weights();
    let mut last_config_warning: Option<String> = None;

    eprintln!(
        "[rust-bayes-explore] Loaded sweep-config ({}): {} Cartesian configs ({}, dim={}, boards={}) | cap N<={} | alpha={:.2}",
        sweep_cfg.updated_at,
        space.total_configs,
        if space.total_configs > EXACT_ENUM_THRESHOLD {
            "LAZY"
        } else {
            "EXACT"
        },
        space.feature_plan.dim,
        space
            .boards
            .iter()
            .map(|b| b.as_str())
            .collect::<Vec<_>>()
            .join(","),
        sweep_cfg.sampler.max_cell_n,
        sweep_cfg.sampler.frontier_alpha
    );

    // Semantic WAL lookup: reuses cells across overlapping target ladders & config edits.
    // Compares total measured games across (sym, ec, cp) + pol0 tie-breaker so a Sym-only scout
    // can NEVER overwrite a richer full-skill cell!
    let mut measured: BTreeMap<String, CellOutput> = BTreeMap::new();
    let record_cell = |map: &mut BTreeMap<String, CellOutput>, c: CellOutput| {
        let sk = semantic_cell_key(&c.row.axes, c.row.players, c.row.target);
        let replace = map.get(&sk).is_none_or(|prev| {
            (cell_total_measured_games(&c), c.uncertainty.pol0_games)
                >= (cell_total_measured_games(prev), prev.uncertainty.pol0_games)
        });
        if replace {
            map.insert(sk, c);
        }
    };

    let mut carry_over_by_board: HashMap<BoardId, Vec<String>> =
        BoardId::ALL.into_iter().map(|b| (b, Vec::new())).collect();

    let mut total_games: u64 = 0;
    let mut total_leaves: u64 = 0;
    let mut last_evals_per_sec: f64 = 0.0;
    let mut last_games_per_sec: f64 = 0.0;
    let mut last_batch_summary = "Initializing".to_owned();
    let mut iteration: u64 = 0;

    // Load existing loops.json preserving Loops 0..4 verbatim
    let mut raw_other_loops: Vec<serde_json::Value> = Vec::new();
    let mut convergence_history: Vec<ConvergencePoint> = Vec::new();
    if cfg.loops_path.exists()
        && let Ok(text) = std::fs::read_to_string(&cfg.loops_path)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(arr) = val.get("loops").and_then(|v| v.as_array())
    {
        for item in arr {
            if item.get("loop").and_then(serde_json::Value::as_u64) == Some(5) {
                if let Some(ch) = item.get("convergenceHistory")
                    && let Ok(pts) = serde_json::from_value::<Vec<ConvergencePoint>>(ch.clone())
                {
                    let mut by_iter: HashMap<u64, ConvergencePoint> = HashMap::new();
                    for pt in pts {
                        by_iter.insert(pt.iteration, pt);
                    }
                    let mut deduped: Vec<ConvergencePoint> = by_iter.into_values().collect();
                    deduped.sort_by_key(|p| p.iteration);
                    convergence_history = deduped;
                }
            } else {
                raw_other_loops.push(item.clone());
            }
        }
    }

    if cfg.dry_run {
        for ext in ["", "-wal", "-shm"] {
            let p = PathBuf::from(format!("{}{ext}", cfg.sqlite_path.display()));
            if p.exists() {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    let mut engine: Option<BayesWorkerEngine> = None;
    if cfg.dry_run {
        if cfg.load_wal_in_dry_run && cfg.state_dir.exists() {
            let (b_id, tg, tl, cells) = load_persisted_cells_readonly(&cfg.state_dir, cfg.wave);
            iteration = b_id;
            total_games = tg;
            total_leaves = tl;
            for c in cells {
                record_cell(&mut measured, c);
            }
            last_batch_summary = format!(
                "Dry-run loaded {} WAL cells ({total_games} games, iter {iteration})",
                measured.len()
            );
            eprintln!("[rust-bayes-explore] {last_batch_summary}");
        }
    } else {
        let net = load_fast_net_from_checkpoint(&cfg.checkpoint);
        let eng = BayesWorkerEngine::new(
            &net,
            &cfg.state_dir,
            cfg.wave,
            cfg.workers,
            cfg.fibers_per_bank,
        );
        let ready = eng.ready_response();
        iteration = ready.batch_id;
        total_games = ready.total_games_run;
        total_leaves = ready.total_leaves_run;
        for c in ready.cells {
            record_cell(&mut measured, c);
        }
        last_batch_summary = format!(
            "Resumed {} WAL cells ({total_games} games, iter {iteration})",
            measured.len()
        );
        eprintln!(
            "[rust-bayes-explore] In-process Metal engine ready in {:.1}s — {last_batch_summary}",
            ready.wall_sec
        );
        engine = Some(eng);
    }

    let cqr_model = discover_and_load_cqr_model(&cfg.cohorts_path)?;
    let mut bgg_grad_by_p = compute_bgg_gradients(&space, &cohort_deck, cqr_model.as_deref())?;
    let initial_grad_key = (sweep_cfg.updated_at.clone(), space.total_configs);

    let maybe_reload = |sweep_cfg: &mut SweepConfig,
                        sweep_mtime: &mut Option<SystemTime>,
                        space: &mut CartesianSpace,
                        board_weights: &mut HashMap<BoardId, f64>,
                        last_warn: &mut Option<String>|
     -> bool {
        let Ok(meta) = std::fs::metadata(&cfg.sweep_config_path) else {
            return false;
        };
        let cur_mtime = meta.modified().ok();
        if cur_mtime == *sweep_mtime {
            return false;
        }
        match load_sweep_config_with_mtime(&cfg.sweep_config_path).and_then(|(next_cfg, mt)| {
            let next_space =
                CartesianSpace::from_sweep_config(next_cfg.clone()).map_err(|e| anyhow!(e))?;
            Ok((next_cfg, mt, next_space))
        }) {
            Ok((next_cfg, mt, next_space)) => {
                *board_weights = next_space.board_weights();
                *sweep_cfg = next_cfg;
                *sweep_mtime = mt;
                *space = next_space;
                *last_warn = None;
                eprintln!(
                    "[rust-bayes-explore] Hot-reloaded sweep-config ({}): {} Cartesian configs (dim={}, cap={})",
                    sweep_cfg.updated_at,
                    space.total_configs,
                    space.feature_plan.dim,
                    sweep_cfg.sampler.max_cell_n
                );
                true
            }
            Err(err) => {
                *last_warn = Some(format!("Rejected invalid sweep-config edit: {err}"));
                *sweep_mtime = cur_mtime;
                eprintln!(
                    "[rust-bayes-explore] {}",
                    last_warn.as_deref().unwrap_or("")
                );
                false
            }
        }
    };

    let prep_pool = rayon::ThreadPoolBuilder::new()
        .num_threads(6)
        .thread_name(|i| format!("labyrinth-prep-{i}"))
        .build()
        .context("build dedicated 6-thread surrogate prep pool")?;

    // Snapshot & posterior computation
    #[allow(
        clippy::items_after_statements,
        clippy::too_many_arguments,
        clippy::if_not_else
    )]
    async fn compute_and_publish(
        prep_pool: &rayon::ThreadPool,
        status: &str,
        cfg: &BayesExploreCliConfig,
        sweep_cfg: &SweepConfig,
        space: &CartesianSpace,
        board_weights: &HashMap<BoardId, f64>,
        measured: &BTreeMap<String, CellOutput>,
        carry_over_by_board: &mut HashMap<BoardId, Vec<String>>,
        cohort_deck: &AvatarCohortDeck,
        cohort_ids: &[String],
        cqr_model: Option<&BggCqrModelV3>,
        bgg_grad_by_p: &HashMap<usize, BggGradVec>,
        sqlite_writer: &mut SweepSqliteWriter,
        raw_other_loops: &[serde_json::Value],
        convergence_history: &mut Vec<ConvergencePoint>,
        iteration: u64,
        total_games: u64,
        total_leaves: u64,
        last_evals_per_sec: f64,
        last_games_per_sec: f64,
        last_batch_summary: &str,
        last_config_warning: Option<&str>,
    ) -> Result<SnapshotPlan> {
        let t_snap = Instant::now();
        let (
            meta_entries,
            sqlite_config_rows,
            surrogate_rows,
            sqlite_target_curves,
            loops_payload,
            sweep_status,
            prep_ms,
            fit_ms,
            t25_ms,
            t3_ms,
            t4_ms,
            json_ms,
            is_lazy_mode,
            pool_len,
            total_measured_configs,
            total_cartesian,
            measured_by_board,
            headline_board,
            best_j_mean,
            best_j_ci90,
            frontier_width_mean,
            pareto_hv,
            best_id,
            plan_out,
        ) = prep_pool.install(|| -> Result<_> {
        let total_cartesian = space.total_configs;
        let is_lazy_mode = total_cartesian > EXACT_ENUM_THRESHOLD;
        // Expand FeaturePlanSpec with any extra historical categorical values present in WAL
        // while keeping `space`'s active axis[0] as reference so historical WAL rows NEVER alias
        // onto the active baseline!
        let fp_owned = space.expand_feature_plan_for_wal(measured.values().map(|h| &h.row.axes));
        let fp = &fp_owned;
        let max_cell_n = sweep_cfg.sampler.max_cell_n;
        let active_boards = &space.boards;
        let mut pool_rng = Mulberry32::new(
            0x27d4_eb2fu32 ^ ((iteration.wrapping_add(1) as u32).wrapping_mul(2_246_822_519)),
        );

        let lookup_measured_at = |c: &GridConfig, p: usize, t: i16| -> Option<&CellOutput> {
            measured.get(&semantic_cell_key(&c.axes, p, t))
        };
        let lookup_measured = |c: &GridConfig, p: usize| -> Option<&CellOutput> {
            lookup_measured_at(c, p, c.targets_by_p[p])
        };

        // Pre-index measured targets per `rule_only_key`
        let t_min = space.target_range.min;
        let t_max = space.target_range.max;
        let coarse_step = space.target_range.coarse_step;
        let mut measured_targets_by_rule: HashMap<String, Vec<(usize, i16)>> = HashMap::new();
        for h in measured.values() {
            if h.row.games_per_match == 0 && h.uncertainty.sym_games == 0 {
                continue;
            }
            let p = h.row.players.clamp(2, 6);
            let t = h.row.target;
            let rk = rule_only_key(&h.row.axes);
            measured_targets_by_rule.entry(rk).or_default().push((p, t));
        }

        // 1. Build Active Evaluation Pool (1 row per unique ruleset!)
        let mut pool_map: HashMap<String, GridConfig> = HashMap::new();
        let mut pool_keys_set: HashSet<String> = HashSet::new();
        let mut measured_keys_by_board: HashMap<BoardId, HashSet<String>> = BoardId::ALL
            .into_iter()
            .map(|b| (b, HashSet::new()))
            .collect();

        if !is_lazy_mode {
            for c in space.enumerate_all() {
                if measured_targets_by_rule.contains_key(&rule_only_key(&c.axes))
                    && let Some(s) = measured_keys_by_board.get_mut(&c.board)
                {
                    s.insert(c.key.clone());
                }
                pool_keys_set.insert(c.key.clone());
                pool_map.insert(c.key.clone(), c);
            }
        } else {
            let active_measured =
                space.find_active_measured_configs(measured.values().map(|c| &c.row));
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
                        if let Some(parsed) = space.parse_active_key(k)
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
                                if let Some(h) = lookup_measured_at(c, p, t)
                                    && cell_has_skill_data(h)
                                    && h.row.hard_gate_passed
                                {
                                    let pi = p - 2;
                                    let pm = f64::from(h.row.pareto_mean);
                                    best_by_p[pi] =
                                        Some(best_by_p[pi].map_or(pm, |prev| prev.max(pm)));
                                }
                            }
                        }
                        let mut sum = 0.0f64;
                        let mut cnt = 0usize;
                        for b in best_by_p.into_iter().flatten() {
                            sum += b;
                            cnt += 1;
                        }
                        // Slight coverage bonus so 5-player-count champions outrank noisy 1-cell scouts
                        let score = if cnt > 0 {
                            (sum / (cnt as f64)) - 1.5 * ((5 - cnt) as f64)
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
                        space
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
                let bw = board_weights.get(&bd).copied().unwrap_or(0.25);
                let probe_target = ((PROBE_TOTAL_BUDGET as f64 * bw).round() as usize).max(80);
                let mut added = 0usize;
                while added < probe_target {
                    let Some(c) = space.sample_unmeasured(bd, &pool_keys_set, &mut pool_rng) else {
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

        // 2. Full-WAL Two-Regime Hierarchical Pooled Ridge (v2 Bounded RBF + Rule×Target Slopes)
        //    + CRN Control Variates + Margin Co-Kriging
        let SurrogateStageOutput {
            crn_cv,
            hier_results,
            ec_margin_aux,
            ec_margin_rho,
            cp_margin_aux,
            cp_margin_rho,
        } = fit_surrogate_stage(measured, fp);
        let fit_ms = t_snap.elapsed().as_secs_f64() * 1000.0;
        let t_stage25 = Instant::now();
        let target_basis = TargetCurveBasis::new(fp, t_min, t_max);

        // 2.5. Per-Ruleset Decoupled Target Curve Sweep (`t in target_min..=target_max` for each P=2..=6)
        // Uses bit-exact algebraic factorization `predict_ridge_target_curve_exact` (~15-20x faster,
        // zero per-target heap `SparseRow` allocs) and skips allocating full `Vec<TargetCurvePoint>`
        // structs for the ~95% of pool configs that are neither frontier nor persisted curves!
        let s25_ctx = Stage25Context {
            fp,
            hier_results: &hier_results,
            crn_cv: &crn_cv,
            ec_margin_aux: &ec_margin_aux,
            ec_margin_rho,
            cp_margin_aux: &cp_margin_aux,
            cp_margin_rho,
            target_basis: &target_basis,
            bgg_grad_by_p,
            measured,
            measured_targets_by_rule: &measured_targets_by_rule,
            t_min,
            t_max,
        };
        let n_t_global = target_basis.n_t;
        let target_opts: Vec<RulesetTargetOpt> = pool
            .par_iter()
            .map_init(
                || Stage25Scratch::new(n_t_global),
                |sc, c| evaluate_config_target_opt(&s25_ctx, sc, c, false).0,
            )
            .collect();

        for (c, opt) in pool.iter_mut().zip(target_opts.iter()) {
            c.targets_by_p = opt.optimal;
            c.label = format_decoupled_label(&c.axes, c.board, &c.targets_by_p);
            c.sparse = eval_feature_sparse_avg(fp, &c.axes, &c.targets_by_p);
        }
        let t25_ms = t_stage25.elapsed().as_secs_f64() * 1000.0;
        let t_stage3 = Instant::now();

        let mut surrogate_rows: Vec<SqliteSurrogateRow> = Vec::with_capacity(140);
        for (pi, &p) in PLAYERS.iter().enumerate() {
            for mi in 0..NUM_METRICS {
                let fit = &hier_results[mi].per_p_fits[pi];
                let gm = hier_results[mi].grand_by_p[pi];
                surrogate_rows.push(SqliteSurrogateRow {
                    players: p as i32,
                    metric: METRIC_NAMES[mi].to_owned(),
                    dim: fit.dim as i32,
                    n_obs: fit.n_obs as i32,
                    tau2: fit.tau2,
                    grand_mean: gm,
                    beta_f32: pack_beta_f32(&fit.beta),
                    cov_upper_f32: Some(pack_cov_upper_f32(&fit.cov_beta, fit.dim)),
                });
            }
        }

        // Build D-optimal equalization covariance matrix (normalized average of `exp_minus_clb` & `turns` 4P cov)
        let d_opt_dim = fp.dim;
        let mut d_opt_cov = vec![0.0f64; d_opt_dim * d_opt_dim];
        let cov_ec = &hier_results[0].per_p_fits[2].cov_beta;
        let cov_tr = &hier_results[4].per_p_fits[2].cov_beta;
        let scale_ec = 1.0 / (METRIC_BASE_PRIOR_SD[0] * METRIC_BASE_PRIOR_SD[0]);
        let scale_tr = 1.0 / (METRIC_BASE_PRIOR_SD[4] * METRIC_BASE_PRIOR_SD[4]);
        for k in 0..(d_opt_dim * d_opt_dim) {
            d_opt_cov[k] = 0.6 * cov_ec[k] * scale_ec + 0.4 * cov_tr[k] * scale_tr;
        }

        // 3. Parallel 5x5 Multi-Output Co-Kriging Posterior + Correlated 5-Vector Cholesky MC Draws
        // Keep `s_draws >= 64` (background publisher!) to prevent 32-draw extreme-value `lcb_star` inflation.
        let s_draws = cfg.mc_draws.min(if pool.len() <= 4500 {
            120
        } else {
            64
        });

        let post_and_slices: Vec<([PosteriorCell; 5], Vec<PlayerCountTelemetrySlice>)> = pool
            .par_iter()
            .enumerate()
            .map(|(ci, c)| {
                // Deterministic CRN seed keyed strictly by `c.key` (never `iteration` or mutable
                // pool index `ci`) to eliminate fake MC leaderboard jitter and preserve SQLite
                // dirty-row hash stability across publishes!
                let seed = stage3_mc_seed(&c.key);
                let mut randn = NormalSampler::new(seed);

                // Precompute per-player-count exact sparse feature rows at each `p`'s optimal target `T*(R)`
                let rule_base = precompute_rule_base(fp, &c.axes);
                let cell_rows: [SparseRow; 5] = std::array::from_fn(|pi| {
                    let p = PLAYERS[pi];
                    eval_feature_sparse_from_base(fp, &rule_base, p, c.targets_by_p[p])
                });

                // Collect direct measurements at `T*(R)` for metadata (`n`, `sym_n`, `ec_n`, `cp_n`)
                let hits: [Option<&CellOutput>; 5] = [
                    lookup_measured(c, 2),
                    lookup_measured(c, 3),
                    lookup_measured(c, 4),
                    lookup_measured(c, 5),
                    lookup_measured(c, 6),
                ];

                let mut prior_vecs = [[0.0f64; NUM_METRICS]; 5];
                let mut post_means = [[0.0f64; NUM_METRICS]; 5];
                let mut chol_factors = [[[0.0f64; 5]; 5]; NUM_METRICS];

                // For each metric `mi`, run joint 5x5 Co-Kriging conditioning across p = 2..=6 using
                // Stage 2.5's exact 1D GP pseudo-observations (preserving ALL off-peak + opt_t targets!).
                for mi in 0..NUM_METRICS {
                    let (lo, hi) = METRIC_BOUNDS[mi];
                    let hr = &hier_results[mi];
                    let mut mu_5 = [0.0f64; 5];
                    let mut epi_5 = [0.0f64; 5];
                    for pi in 0..5 {
                        let fit = &hr.per_p_fits[pi];
                        let (pr_mean, pr_var) = if fit.n_obs >= 12 {
                            predict_ridge_sparse(fit, &cell_rows[pi])
                        } else {
                            (
                                hr.grand_by_p[pi],
                                METRIC_BASE_PRIOR_SD[mi] * METRIC_BASE_PRIOR_SD[mi],
                            )
                        };
                        mu_5[pi] = pr_mean.clamp(lo, hi);
                        prior_vecs[pi][mi] = mu_5[pi];
                        epi_5[pi] = (pr_var - fit.tau2).max(0.0);
                    }
                    // Prior 5x5 covariance = Sigma_tau + shared epistemic ridge variance
                    let mut sigma_5 = hr.sigma_tau;
                    for a in 0..5 {
                        sigma_5[a][a] += epi_5[a];
                        for b in (a + 1)..5 {
                            let r_epi = if a == 0 { 0.35 } else { 0.75 };
                            let e_ab = r_epi * (epi_5[a] * epi_5[b]).sqrt();
                            sigma_5[a][b] += e_ab;
                            sigma_5[b][a] += e_ab;
                        }
                    }

                    let mut obs_5: [Option<f64>; 5] = [None; 5];
                    let mut obs_var_5 = [f64::INFINITY; 5];
                    for pi in 0..5 {
                        if let Some((gp_obs_val, gp_obs_v)) = target_opts[ci].gp_pseudo_obs[pi][mi]
                        {
                            obs_5[pi] = Some(gp_obs_val);
                            obs_var_5[pi] = gp_obs_v;
                        }
                    }

                    let (pm_5, pc_5) = cokriging_update_5p(&mu_5, &sigma_5, &obs_5, &obs_var_5);
                    for pi in 0..5 {
                        post_means[pi][mi] = pm_5[pi].clamp(lo, hi);
                    }
                    chol_factors[mi] = cholesky_5x5(&pc_5);
                }

                // Draw `s_draws` CORRELATED 5-player metric vectors via exact 5x5 Cholesky factors!
                let mut pm_draws_5 = vec![vec![0.0f32; s_draws]; 5];
                let mut bgg_delta_5 = vec![vec![0.0f32; s_draws]; 5];
                let mut ok_draws_5 = vec![vec![0u8; s_draws]; 5];
                let mut ok_sums = [0usize; 5];

                for s in 0..s_draws {
                    let mut tmp_by_p = post_means;
                    for mi in 0..NUM_METRICS {
                        let (lo, hi) = METRIC_BOUNDS[mi];
                        let z = [
                            randn.sample(),
                            randn.sample(),
                            randn.sample(),
                            randn.sample(),
                            randn.sample(),
                        ];
                        let l = &chol_factors[mi];
                        for pi in 0..5 {
                            let mut delta = 0.0;
                            for k in 0..=pi {
                                delta += l[pi][k] * z[k];
                            }
                            tmp_by_p[pi][mi] = (post_means[pi][mi] + delta).clamp(lo, hi);
                        }
                    }
                    for pi in 0..5 {
                        let p = PLAYERS[pi];
                        let g_p = &bgg_grad_by_p[&p];
                        let sc = score_cell_ai(&tmp_by_p[pi], p);
                        pm_draws_5[pi][s] = sc.pm as f32;
                        ok_draws_5[pi][s] = u8::from(sc.ok);
                        if sc.ok {
                            ok_sums[pi] += 1;
                        }
                        let d_lift = 0.5 * (tmp_by_p[pi][0] - post_means[pi][0])
                            + 0.5 * (tmp_by_p[pi][1] - post_means[pi][1]);
                        let bd = g_p.turns * (tmp_by_p[pi][4] - post_means[pi][4])
                            + g_p.sd_plus_draw * (tmp_by_p[pi][7] - post_means[pi][7])
                            + g_p.unclamp_loss * (tmp_by_p[pi][12] - post_means[pi][12])
                            + g_p.void_live * (tmp_by_p[pi][18] - post_means[pi][18])
                            + g_p.ded * (tmp_by_p[pi][19] - post_means[pi][19])
                            + g_p.max_fizzle * (tmp_by_p[pi][16] - post_means[pi][16])
                            + g_p.dead_ends * (tmp_by_p[pi][20] - post_means[pi][20])
                            + g_p.voids * (tmp_by_p[pi][21] - post_means[pi][21])
                            + g_p.skill_lift * d_lift
                            + g_p.scoring_rate * (tmp_by_p[pi][13] - post_means[pi][13]);
                        bgg_delta_5[pi][s] = bd as f32;
                    }
                }

                let mut cells_vec: Vec<PosteriorCell> = Vec::with_capacity(5);
                let mut slices: Vec<PlayerCountTelemetrySlice> = Vec::with_capacity(5);
                for pi in 0..5 {
                    let p = PLAYERS[pi];
                    let n = hits[pi].map_or(0, |h| h.row.games_per_match);
                    let (_, ec_n, _) = hits[pi].map_or((0, 0, 0), cell_match_counts);
                    let prior_pm = score_cell_ai(&prior_vecs[pi], p).pm;
                    let point_ai = score_cell_ai(&post_means[pi], p);
                    let mut sorted_pm: Vec<f64> =
                        pm_draws_5[pi].iter().map(|&x| f64::from(x)).collect();
                    sorted_pm.sort_by(f64::total_cmp);
                    let pm_mean = sorted_pm.iter().sum::<f64>() / (s_draws as f64);
                    let pm_var = sorted_pm
                        .iter()
                        .map(|&x| (x - pm_mean) * (x - pm_mean))
                        .sum::<f64>()
                        / ((s_draws.saturating_sub(1).max(1)) as f64);
                    slices.push(to_telemetry_slice(p, &post_means[pi]));
                    cells_vec.push(PosteriorCell {
                        n,
                        ec_n,
                        curve_sym_n: target_opts[ci].curve_sym_n[pi],
                        curve_ec_n: target_opts[ci].curve_ec_n[pi],
                        curve_max_p_ok: target_opts[ci].curve_max_p_ok[pi],
                        post_mean: post_means[pi],
                        prior_pm,
                        point_ai,
                        pm_draws: std::mem::take(&mut pm_draws_5[pi]),
                        bgg_delta_draws: std::mem::take(&mut bgg_delta_5[pi]),
                        ok_draws: std::mem::take(&mut ok_draws_5[pi]),
                        pm_mean,
                        se_pm: pm_var.sqrt(),
                        ci90_pm: [quantile(&sorted_pm, 0.05), quantile(&sorted_pm, 0.95)],
                        p_ok: (ok_sums[pi] as f64) / (s_draws as f64),
                    });
                }

                let arr: [PosteriorCell; 5] = match cells_vec.try_into() {
                    Ok(a) => a,
                    Err(_) => unreachable!("5 player counts"),
                };
                (arr, slices)
            })
            .collect();

        let t3_ms = t_stage3.elapsed().as_secs_f64() * 1000.0;
        let t_stage4 = Instant::now();
        // 4. Parallel exact Audience evaluation per active board + players=0 Audience Ridge Surrogates
        let mut aud_by_key: HashMap<String, RankedAudienceResult> =
            HashMap::with_capacity(pool.len());
        for &bd in active_boards {
            let bd_indices: Vec<usize> = pool
                .iter()
                .enumerate()
                .filter_map(|(i, c)| (c.board == bd).then_some(i))
                .collect();
            if bd_indices.is_empty() {
                continue;
            }
            let inputs: Vec<AudienceInput<'_>> = bd_indices
                .iter()
                .map(|&i| AudienceInput {
                    permutation_id: &pool[i].key,
                    label: &pool[i].label,
                    ruleset: &pool[i].ruleset,
                    slices: &post_and_slices[i].1,
                })
                .collect();
            for r in rank_permutations_on_audience_pareto_frontier(&inputs, cohort_deck) {
                aud_by_key.insert(r.permutation_id.clone(), r);
            }
        }

        // Compute exact unified BGG CQR v3 evaluations in parallel across the entire Active Pool!
        let cqr_by_ci: Vec<Option<CqrEvaluationOutput>> = if let Some(model) = cqr_model {
            pool.par_iter()
                .enumerate()
                .map(|(ci, c)| {
                    let cells = &post_and_slices[ci].0;
                    let aud = &aud_by_key[&c.key];
                    let mut sk_s = 0.0;
                    let mut pc_s = 0.0;
                    let mut ar_s = 0.0;
                    let mut fr_s = 0.0;
                    let mut tr_s = 0.0;
                    let mut p95_m = 0.0f64;
                    let mut sd_s = 0.0;
                    let mut ls_s = 0.0;
                    let mut de_s = 0.0;
                    let mut vl_s = 0.0;
                    let mut sr_s = 0.0;
                    let mut n_sum = 0usize;
                    for pc in cells {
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
                    let avg_n = ((n_sum as f64) / 5.0).round();
                    let ai_in = CqrTelemetryInput {
                        skill: round_n(sk_s / 5.0, 10.0),
                        pacing: round_n(pc_s / 5.0, 10.0),
                        arc: round_n(ar_s / 5.0, 10.0),
                        fairness: round_n(fr_s / 5.0, 10.0),
                        turns: round_n(tr_s / 5.0, 10.0),
                        p95: p95_m.round(),
                        sd_pct: round_n((sd_s / 5.0) * 100.0, 10.0),
                        loss_pct: round_n((ls_s / 5.0) * 100.0, 10.0),
                        ded: round_n(de_s / 5.0, 100.0),
                        vl: round_n(vl_s / 5.0, 100.0),
                        avg_n,
                        scoring_rate: Some(sr_s / 5.0),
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
            .map(|ci| {
                cqr_by_ci[ci].map_or_else(|| aud_by_key[&pool[ci].key].coalition, |c| c.cqr_bgg)
            })
            .collect();

        // Fit players=0 Audience ridge surrogates on entire Active Evaluation Pool (Rayon-parallel!)
        let aud_sparse_refs: Vec<&crate::bayes_surrogate::SparseRow> =
            pool.iter().map(|c| &c.sparse).collect();
        let aud_csr = pack_csr_matrix(&aud_sparse_refs, fp.dim);
        let aud_ses = vec![0.015f64; pool.len()];

        let mut aud_specs: Vec<(String, f64, Vec<f64>)> =
            Vec::with_capacity(12 + cohort_ids.len() * 2);
        if cqr_model.is_some() {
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
        for cid in cohort_ids {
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
        surrogate_rows.extend(aud_surrogates);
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
                    for pc in cells {
                        sum_ai += f64::from(pc.pm_draws[s]);
                        sum_bd += f64::from(pc.bgg_delta_draws[s]);
                        if pc.ok_draws[s] == 0 {
                            all_ok = 0;
                        }
                    }
                    let ai5 = sum_ai / 5.0;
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
                .filter_map(|(i, c)| (c.board == bd).then_some(i))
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
                let mut ai_arr: Vec<f64> =
                    joint_draws[ci].0.iter().map(|&x| f64::from(x)).collect();
                let mut bgg_arr: Vec<f64> =
                    joint_draws[ci].1.iter().map(|&x| f64::from(x)).collect();
                j_arr.sort_by(f64::total_cmp);
                ai_arr.sort_by(f64::total_cmp);
                bgg_arr.sort_by(f64::total_cmp);

                let sf = s_draws as f64;
                let sf_m1 = (s_draws.saturating_sub(1).max(1)) as f64;
                let j_mean = j_arr.iter().sum::<f64>() / sf;
                let j_var = j_arr.iter().map(|&x| (x - j_mean).powi(2)).sum::<f64>() / sf_m1;
                let ai_mean = ai_arr.iter().sum::<f64>() / sf;
                let ai_var = ai_arr.iter().map(|&x| (x - ai_mean).powi(2)).sum::<f64>() / sf_m1;
                let prior_ai_mean = cells.iter().map(|c| c.prior_pm).sum::<f64>() / 5.0;
                let p_gate_pass = joint_draws[ci].3.iter().map(|&x| f64::from(x)).sum::<f64>() / sf;

                let mut min_n = usize::MAX;
                let mut max_n = 0usize;
                let mut sum_n = 0usize;
                let mut next_p = 2usize;
                let mut best_sc = -1.0f64;
                for (pi, &p) in PLAYERS.iter().enumerate() {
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
                        if let Some(h) = lookup_measured_at(&pool[ci], p_m, t_m) {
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

        // Per-board incumbent 95% LCB
        let mut lcb_star: HashMap<BoardId, f64> = BoardId::ALL
            .into_iter()
            .map(|b| (b, f64::NEG_INFINITY))
            .collect();
        for s in &stats_per_cfg {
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
                    .filter(|s| pool[s.ci].board == bd)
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
        let materialize_and_reconcile = |cis: &[usize]| -> HashMap<usize, [Vec<TargetCurvePoint>; 5]> {
            cis.par_iter()
                .map_init(
                    || Stage25Scratch::new(n_t_global),
                    |sc, &ci| {
                        let c = &pool[ci];
                        let (_, curves_opt) = evaluate_config_target_opt(&s25_ctx, sc, c, true);
                        let mut curves = curves_opt?;
                        let cells = &post_and_slices[ci].0;
                        let exact_base_bgg = primary_bgg_by_ci[ci];
                        for (pi, &p) in PLAYERS.iter().enumerate() {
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
        };

        let frontier_curve_cis: Vec<usize> = if t_max > t_min {
            stats_per_cfg
                .iter()
                .filter_map(|s| {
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
        let mut materialized_curves = materialize_and_reconcile(&frontier_curve_cis);

        for s in &stats_per_cfg {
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
            for (pi, &p) in PLAYERS.iter().enumerate() {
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
                let w_equal =
                    depth_decay * se_cost * (0.25 + 0.75 * s.p_gate_pass) * completion_boost;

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
                // ±coarse_step outward probes from the board's current measured target span,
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
                    if let Some(pts) = measured_targets_by_rule.get(&rk_c) {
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

        let alpha = sweep_cfg.sampler.frontier_alpha.clamp(0.0, 1.0);
        for &bd in active_boards {
            let rf = raw_front_by_board[&bd];
            let re = raw_equal_by_board[&bd];
            let bw = board_weights.get(&bd).copied().unwrap_or(0.25);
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
            let m_cnt = measured_keys_by_board[&bd].len();
            let u_cnt = space.per_board_total.saturating_sub(m_cnt);
            let u_eff =
                u_cnt.min(((0.6 * (uncapped_meas_cfgs[&bd] as f64)).round() as usize).max(400));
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
                .filter(|s| pool[s.ci].board == bd && pool[s.ci].coherent && s.p_gate_pass >= 0.5)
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
                pareto_hv = compute_hypervolume(&hv_points, 70.0, 70.0);
            }
        }

        // 8. Select rows to persist (ALL WAL-measured rulesets + Top 2,500 surrogates) & update carry-over elites
        let measured_stats: Vec<&CfgStat> = stats_per_cfg
            .iter()
            .filter(|s| s.rule_has_wal_games)
            .collect();
        let mut unmeasured_stats: Vec<&CfgStat> = stats_per_cfg
            .iter()
            .filter(|s| !s.rule_has_wal_games)
            .collect();

        for &bd in active_boards {
            let mut bd_u: Vec<&CfgStat> = unmeasured_stats
                .iter()
                .copied()
                .filter(|s| pool[s.ci].board == bd)
                .collect();
            // Rank unmeasured carry-over elites by `j_ci90[1]` (UCB) so high-uncertainty promising
            // interaction regions survive across probes instead of collapsing to point mean!
            bd_u.sort_by(|a, b| {
                usize::from(pareto_set.contains(&b.ci))
                    .cmp(&usize::from(pareto_set.contains(&a.ci)))
                    .then_with(|| b.j_ci90[1].total_cmp(&a.j_ci90[1]))
            });
            carry_over_by_board.insert(
                bd,
                bd_u.into_iter()
                    .take(CARRY_OVER_PER_BOARD)
                    .map(|s| pool[s.ci].key.clone())
                    .collect(),
            );
        }

        if unmeasured_stats.len() > MAX_PERSISTED_SURROGATES {
            unmeasured_stats.sort_by(|a, b| {
                usize::from(pareto_set.contains(&b.ci))
                    .cmp(&usize::from(pareto_set.contains(&a.ci)))
                    .then_with(|| b.j_ci90[1].total_cmp(&a.j_ci90[1]))
            });
            unmeasured_stats.truncate(MAX_PERSISTED_SURROGATES);
        }

        let mut to_persist: Vec<&CfgStat> =
            Vec::with_capacity(measured_stats.len() + unmeasured_stats.len());
        to_persist.extend_from_slice(&measured_stats);
        to_persist.extend_from_slice(&unmeasured_stats);

        let prep_ms = t_snap.elapsed().as_secs_f64() * 1000.0;
        let t_json = Instant::now();
        let mut measured_by_board: HashMap<BoardId, usize> =
            BoardId::ALL.into_iter().map(|b| (b, 0)).collect();
        let mut total_measured_configs = 0usize;
        let mut total_measured_cells = 0usize;
        let mut settled_count = 0usize;

        let built_rows = to_persist
            .par_iter()
            .map(|s| -> Result<_> {
                let c = &pool[s.ci];
                let cells = &post_and_slices[s.ci].0;
                let aud = &aud_by_key[&c.key];
                let is_meas = s.rule_has_wal_games;
                let all_settled = is_pruned_scout_rule(cells, s.p_gate_pass)
                    || PLAYERS.iter().enumerate().all(|(pi, &p)| {
                        let pc = &cells[pi];
                        pc.ec_n >= cap_for_players(max_cell_n, p) || is_pruned_scout_cell(pc)
                    });
                let bucket = if all_settled {
                    "settled"
                } else if cfg_front_score[s.ci] >= cfg_equal_score[s.ci] && s.p_gate_pass >= 0.4 {
                    "lucb"
                } else {
                    "coverage"
                };

                let mut cells_json_vec = Vec::with_capacity(5);
                let mut raw_sum = 0.0;
                let mut raw246_sum = 0.0;
                let mut sk_sum = 0.0;
                let mut pc_sum = 0.0;
                let mut ar_sum = 0.0;
                let mut fr_sum = 0.0;
                let mut tr_sum = 0.0;
                let mut p95_max = 0.0f64;
                let mut sd_sum = 0.0;
                let mut ls_sum = 0.0;
                let mut ded_sum = 0.0;
                let mut vl_sum = 0.0;
                let mut ok_all = true;
                let mut n_sum = 0usize;
                let mut local_meas_cells = 0usize;

                for (pi, &p) in PLAYERS.iter().enumerate() {
                    let pc = &cells[pi];
                    let hit = lookup_measured(c, p);
                    if hit.is_some_and(|h| h.row.games_per_match > 0) {
                        local_meas_cells += 1;
                    }
                    let has_skill = hit.is_some_and(cell_has_skill_data);
                    let raw_pm_v = if has_skill {
                        hit.map_or(pc.pm_mean, |h| f64::from(h.row.pareto_mean))
                    } else {
                        pc.pm_mean
                    };
                    // Export consistent shrunk 5x5 Co-Kriged posterior in `detail_json.cells` so
                    // `PlayerCountStrip` agrees with `TargetCurvesPanel` and `pm` always sits inside `ci90`!
                    let pm_v = pc.pm_mean;
                    let sk_v = pc.point_ai.sk;
                    let pc_v = pc.point_ai.pc;
                    let ar_v = pc.point_ai.ar;
                    let fr_v = pc.point_ai.fr;
                    let tr_v = pc.post_mean[4];
                    let p95_v = pc.post_mean[5];
                    let sd_v = pc.post_mean[7];
                    let ls_v = pc.post_mean[12];
                    let vl_v = pc.post_mean[18];
                    let de_v = pc.post_mean[19];
                    let ok_v = pc.p_ok >= 0.5;

                    raw_sum += raw_pm_v;
                    if matches!(p, 2 | 4 | 6) {
                        raw246_sum += raw_pm_v;
                    }
                    sk_sum += sk_v;
                    pc_sum += pc_v;
                    ar_sum += ar_v;
                    fr_sum += fr_v;
                    tr_sum += tr_v;
                    p95_max = p95_max.max(p95_v);
                    sd_sum += sd_v;
                    ls_sum += ls_v;
                    ded_sum += de_v;
                    vl_sum += vl_v;
                    if !ok_v {
                        ok_all = false;
                    }
                    n_sum += pc.n;

                    cells_json_vec.push(serde_json::json!({
                        "p": p,
                        "t": c.targets_by_p[p],
                        "n": pc.n,
                        "pm": round_n(pm_v, 100.0),
                        "sk": round_n(sk_v, 10.0),
                        "pc": round_n(pc_v, 10.0),
                        "ar": round_n(ar_v, 10.0),
                        "fr": round_n(fr_v, 10.0),
                        "tr": round_n(tr_v, 10.0),
                        "p95": p95_v.round() as i64,
                        "sd": round_n(sd_v * 100.0, 10.0),
                        "ls": round_n(ls_v * 100.0, 10.0),
                        "vl": round_n(vl_v, 100.0),
                        "de": round_n(de_v, 100.0),
                        "ok": ok_v,
                        "se": round_n(pc.se_pm, 100.0),
                        "ci90": [round_n(pc.ci90_pm[0], 100.0), round_n(pc.ci90_pm[1], 100.0)],
                        "pOk": round_n(pc.p_ok, 1000.0),
                    }));
                }

                let ai246 = (cells[0].pm_mean + cells[2].pm_mean + cells[4].pm_mean) / 3.0;
                let avg_n = ((n_sum as f64) / 5.0).round() as i32;
                let primary_bgg = primary_bgg_by_ci[s.ci];
                let cqr_opt = cqr_by_ci[s.ci].map(|cq| {
                    cq.with_uncertainty(CqrUncertaintyOptions {
                        is_surrogate: !s.rule_has_wal_games || avg_n == 0,
                        avg_n: Some(f64::from(avg_n)),
                        surrogate_bgg_ci90: Some(s.bgg_ci90),
                        include_bridge_epistemic_sd: true,
                    })
                });
                let bgg_norm = cqr_opt.map_or_else(
                    || ((primary_bgg - 3.0) * 20.0).clamp(0.0, 100.0),
                    |cq| cq.bgg_norm_100,
                );
                let joint246 = 0.55 * ai246 + 0.45 * bgg_norm;
                let loss_pct = round_n((ls_sum / 5.0) * 100.0, 10.0);
                let ded = round_n(ded_sum / 5.0, 100.0);
                let teach_min = round_n(aud.teach_min, 100.0);

                let ai_json = serde_json::json!({
                    "raw": round_n(raw_sum / 5.0, 100.0),
                    "raw246": round_n(raw246_sum / 3.0, 100.0),
                    "eb246": round_n(ai246, 100.0),
                    "eb5": round_n(s.ai_mean, 100.0),
                    "se": round_n(s.ai_se, 100.0),
                    "stratumMu0": round_n(s.prior_ai_mean, 100.0),
                    "ci90Lo": round_n(s.ai_ci90[0], 100.0),
                    "ci90Hi": round_n(s.ai_ci90[1], 100.0),
                    "ci95Lo": round_n(s.ai_ci95[0], 100.0),
                    "ci95Hi": round_n(s.ai_ci95[1], 100.0),
                    "pGatePass": round_n(s.p_gate_pass, 1000.0),
                    "avgN": avg_n,
                    "skill": round_n(sk_sum / 5.0, 10.0),
                    "pacing": round_n(pc_sum / 5.0, 10.0),
                    "arc": round_n(ar_sum / 5.0, 10.0),
                    "fairness": round_n(fr_sum / 5.0, 10.0),
                    "turns": round_n(tr_sum / 5.0, 10.0),
                    "p95": p95_max.round() as i64,
                    "sdPct": round_n((sd_sum / 5.0) * 100.0, 10.0),
                    "lossPct": loss_pct,
                    "ded": ded,
                    "vl": round_n(vl_sum / 5.0, 100.0),
                });

                let mut audience_summary_json = serde_json::json!({
                    "coalition": round_n(aud.coalition, 10000.0),
                    "bggNorm100": round_n(bgg_norm, 100.0),
                    "coreBgg": round_n(aud.core_bgg, 1000.0),
                    "addrBgg": round_n(aud.addr_bgg, 1000.0),
                    "buyerBgg": round_n(aud.buyer_bgg, 1000.0),
                    "churnPct": round_n(aud.churn_pct, 100.0),
                    "strategy24p": round_n(aud.strategy_24p, 1000.0),
                    "social46p": round_n(aud.social_46p, 1000.0),
                    "lossAversion": round_n(aud.loss_aversion, 1000.0),
                    "teachMin": teach_min,
                    "weight": round_n(aud.weight, 100.0),
                    "playTimeMin": aud.play_time_min,
                    "sweetMaxP": aud.sweet_max_p,
                    "bestAt": aud.best_at,
                    "paretoAudience": aud.pareto_audience,
                });
                if let Some(cq) = cqr_opt
                    && let Some(obj) = audience_summary_json.as_object_mut()
                {
                    obj.insert("cqrBgg".to_owned(), serde_json::json!(cq.cqr_bgg));
                    obj.insert(
                        "cqrCatalogBgg".to_owned(),
                        serde_json::json!(cq.cqr_catalog_bgg),
                    );
                    obj.insert(
                        "cqrExecDelta".to_owned(),
                        serde_json::json!(cq.cqr_exec_delta),
                    );
                    obj.insert("cqr80".to_owned(), serde_json::json!(cq.cqr80));
                    obj.insert("cqr90".to_owned(), serde_json::json!(cq.cqr90));
                    obj.insert("probBgg750".to_owned(), serde_json::json!(cq.prob_bgg750));
                    obj.insert("probBgg785".to_owned(), serde_json::json!(cq.prob_bgg785));
                }

                let cohorts_json: Vec<serde_json::Value> = aud
                    .cohorts
                    .iter()
                    .map(|(cid, bgg, ch)| {
                        serde_json::json!({
                            "id": cid,
                            "bgg": round_n(*bgg, 100.0),
                            "churn": round_n(*ch * 100.0, 10.0),
                        })
                    })
                    .collect();

                let topt = &target_opts[s.ci];
                let target_opt_json = serde_json::json!({
                    "optimal": [
                        topt.optimal[2],
                        topt.optimal[3],
                        topt.optimal[4],
                        topt.optimal[5],
                        topt.optimal[6],
                    ],
                    "monotonic": [
                        topt.monotonic[2],
                        topt.monotonic[3],
                        topt.monotonic[4],
                        topt.monotonic[5],
                        topt.monotonic[6],
                    ],
                    "atBounds": topt.at_bounds,
                    "range": [t_min, t_max],
                });
                let detail_json = serde_json::json!({
                    "cells": cells_json_vec,
                    "frictions": aud.frictions,
                    "cohorts": cohorts_json,
                    "poll": aud.poll,
                    "targetOpt": target_opt_json,
                });

                let bayes_json = serde_json::json!({
                    "source": if is_meas { "measured" } else { "surrogate" },
                    "joint5Mean": round_n(s.j_mean, 100.0),
                    "joint5Sd": round_n(s.j_sd, 100.0),
                    "joint5Ci90": [round_n(s.j_ci90[0], 100.0), round_n(s.j_ci90[1], 100.0)],
                    "joint5Ci95": [round_n(s.j_ci95[0], 100.0), round_n(s.j_ci95[1], 100.0)],
                    "bggCi90": [round_n(s.bgg_ci90[0], 1000.0), round_n(s.bgg_ci90[1], 1000.0)],
                    "pGatePass": round_n(s.p_gate_pass, 1000.0),
                    "pPareto": round_n(s.p_pareto, 1000.0),
                    "pTopK": round_n(s.p_top_k, 1000.0),
                    "acquisitionScore": round_n(cfg_acq_score[s.ci], 100.0),
                    "acquisitionBucket": bucket,
                    "nextTargetP": s.next_target_p,
                    "minCellN": s.min_cell_n,
                    "maxCellN": s.max_cell_n,
                    "totalGames": s.rule_total_games.max(s.total_cell_games),
                    "targetOpt": target_opt_json,
                });

                let tags: Vec<&str> = if is_meas {
                    if c.board == BoardId::Open {
                        vec!["v9"]
                    } else {
                        vec!["v9", c.board.as_str()]
                    }
                } else {
                    vec!["v9-surrogate"]
                };

                let row = SqliteConfigRow {
                    key: c.key.clone(),
                    id: c.id.clone(),
                    label: c.label.clone(),
                    board: c.board.as_str().to_owned(),
                    turn_order: c.axes.turn_order.clone(),
                    hazards: c.axes.hazards.clone(),
                    void_rule: c.axes.void_rule.clone(),
                    hazard_move: c.axes.hazard_move.clone(),
                    luck: c.axes.luck.clone(),
                    sanctuary_slot: c.axes.sanctuary_slot.clone(),
                    sanctuary_mode: c.axes.sanctuary_mode.clone(),
                    know_how_override: c.axes.know_how_override.clone(),
                    command: c.axes.command.clone(),
                    deck_exhaustion: effective_deck_exhaustion(&c.axes.deck_exhaustion).to_owned(),
                    target_seg: c.target_seg.clone(),
                    source: if is_meas { "measured" } else { "surrogate" },
                    coherent: i32::from(c.coherent),
                    ok_all: i32::from(ok_all),
                    joint_pareto_std: i32::from(pareto_set.contains(&s.ci)),
                    avg_n,
                    eb246: round_n(ai246, 100.0),
                    eb5: round_n(s.ai_mean, 100.0),
                    raw_ai: round_n(raw_sum / 5.0, 100.0),
                    coalition: round_n(aud.coalition, 10000.0),
                    joint_score: round_n(joint246, 100.0),
                    joint_score_5p: round_n(s.j_mean, 100.0),
                    loss_pct,
                    ded,
                    teach_min,
                    acq_score: round_n(cfg_acq_score[s.ci], 100.0),
                    tags_json: serde_json::to_string(&tags)?,
                    axes_json: serde_json::to_string(&c.axes)?,
                    ai_json: ai_json.to_string(),
                    audience_summary_json: audience_summary_json.to_string(),
                    bayes_json: bayes_json.to_string(),
                    detail_json: detail_json.to_string(),
                };
                Ok((row, is_meas.then_some(c.board), local_meas_cells, all_settled))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut sqlite_config_rows: Vec<SqliteConfigRow> = Vec::with_capacity(built_rows.len());
        for (row, meas_bd, mc, is_set) in built_rows {
            if let Some(bd) = meas_bd {
                *measured_by_board.entry(bd).or_insert(0) += 1;
                total_measured_configs += 1;
            }
            total_measured_cells += mc;
            if is_set {
                settled_count += 1;
            }
            sqlite_config_rows.push(row);
        }
        let json_ms = t_json.elapsed().as_secs_f64() * 1000.0;

        let mut ranked_headline: Vec<&CfgStat> = stats_per_cfg
            .iter()
            .filter(|s| pool[s.ci].board == headline_board)
            .collect();
        ranked_headline.sort_by(|a, b| {
            usize::from(pool[b.ci].coherent && b.p_gate_pass >= 0.5)
                .cmp(&usize::from(pool[a.ci].coherent && a.p_gate_pass >= 0.5))
                .then_with(|| b.j_mean.total_cmp(&a.j_mean))
        });
        let best = ranked_headline
            .first()
            .copied()
            .ok_or_else(|| anyhow!("no configs on headline board"))?;
        let top8 = &ranked_headline[..ranked_headline.len().min(8)];
        let frontier_width_mean = top8.iter().map(|e| e.j_ci90[1] - e.j_ci90[0]).sum::<f64>()
            / (top8.len().max(1) as f64);
        let now_iso = jiff::Timestamp::now().to_string();

        let bayesian_run = serde_json::json!({
            "status": status,
            "iteration": iteration,
            "activeGridSize": total_cartesian,
            "measuredConfigs": total_measured_configs,
            "totalGames": total_games,
            "totalLeaves": total_leaves,
            "throughputEvalsPerSec": last_evals_per_sec.round() as u64,
            "paretoHypervolume": round_n(pareto_hv, 100.0),
            "paretoFrontierCount": pareto_set.len(),
            "topJoint5": round_n(best.j_mean, 100.0),
            "topJoint5Ci90": [round_n(best.j_ci90[0], 100.0), round_n(best.j_ci90[1], 100.0)],
            "topConfigKey": pool[best.ci].key,
            "acquisitionMix": { "lucbFrac": round_n(alpha, 100.0), "coverageFrac": round_n(1.0 - alpha, 100.0) },
            "updatedAt": now_iso,
        });

        let sweep_status = serde_json::json!({
            "status": if status == "seeding" { "running" } else { status },
            "configUpdatedAt": sweep_cfg.updated_at,
            "activeGridSize": total_cartesian,
            "measuredConfigs": total_measured_configs,
            "measuredCells": total_measured_cells,
            "totalCells": total_cartesian * PLAYERS.len(),
            "walCellCount": measured.len(),
            "totalGames": total_games,
            "iteration": iteration,
            "evalsPerSec": last_evals_per_sec.round() as u64,
            "gamesPerSec": round_n(last_games_per_sec, 100.0),
            "lastBatchSummary": last_batch_summary,
            "warning": last_config_warning,
            "updatedAt": now_iso,
        });

        let conv_pt = ConvergencePoint {
            iteration,
            cumulative_games: total_games,
            measured_configs: total_measured_configs,
            pareto_hypervolume: round_n(pareto_hv, 100.0),
            top_eb5: round_n(best.ai_mean, 100.0),
            top_joint5: round_n(best.j_mean, 100.0),
            top_joint5_ci90: [
                round_n(best.j_ci90[0], 100.0),
                round_n(best.j_ci90[1], 100.0),
            ],
            frontier_width_mean: round_n(frontier_width_mean, 100.0),
            timestamp: now_iso.clone(),
        };
        if let Some(pos) = convergence_history
            .iter()
            .position(|pt| pt.iteration == iteration)
        {
            convergence_history[pos] = conv_pt;
        } else {
            convergence_history.push(conv_pt);
        }
        if convergence_history.len() > 360 {
            let drain_n = convergence_history.len() - 360;
            convergence_history.drain(0..drain_n);
        }

        let best_by_board: Vec<String> = active_boards
            .iter()
            .map(|&bd| {
                let top = stats_per_cfg
                    .iter()
                    .filter(|s| {
                        pool[s.ci].board == bd && pool[s.ci].coherent && s.p_gate_pass >= 0.5
                    })
                    .max_by(|a, b| a.j_mean.total_cmp(&b.j_mean));
                if let Some(t) = top {
                    format!(
                        "{} #1: {} — Joint5 {:.2} [{:.2}, {:.2}] (measured {}/{})",
                        bd.label(),
                        pool[t.ci].label,
                        t.j_mean,
                        t.j_ci90[0],
                        t.j_ci90[1],
                        measured_by_board[&bd],
                        space.per_board_total
                    )
                } else {
                    format!(
                        "{}: {}/{} measured",
                        bd.label(),
                        measured_by_board[&bd],
                        space.per_board_total
                    )
                }
            })
            .collect();

        let board_names = active_boards
            .iter()
            .map(|b| b.label())
            .collect::<Vec<_>>()
            .join(" + ");
        let model_display = format_loop5_model_name(&cfg.model_label);
        let loop5_entry = serde_json::json!({
            "loop": 5,
            "name": format!("Loop 5 — {model_display} + Rust Uncapped SQLite Bayesian Explorer ({board_names})"),
            "model": cfg.model_label,
            "completedAt": now_iso,
            "totalConfigs": total_cartesian,
            "cumulativeGames": total_games,
            "datasetFile": "v9-sweep.sqlite",
            "audienceModelCommit": "rust-audience-parity-v1",
            "epoch": "v9-bayesian",
            "mode": "bayesian-streaming",
            "paretoHypervolume": round_n(pareto_hv, 100.0),
            "topEb5": round_n(best.ai_mean, 100.0),
            "topJoint5": round_n(best.j_mean, 100.0),
            "topJoint5Ci90": [round_n(best.j_ci90[0], 100.0), round_n(best.j_ci90[1], 100.0)],
            "bestConfigKey": pool[best.ci].key,
            "configsEvaluated": total_measured_configs,
            "activeGridSize": total_cartesian,
            "promotedCount": pareto_set.len(),
            "prunedCount": settled_count,
            "acquisitionStrategy": format!("{}-rust-sqlite-cap{}-a{}", if is_lazy_mode { "lazy" } else { "exact" }, max_cell_n, (alpha * 100.0).round() as i64),
            "convergenceHistory": convergence_history,
            "summary": format!("Pure-Rust streaming Bayesian exploration across {total_cartesian} Sweep Designer configs (cap N<={max_cell_n}). Iter {iteration}: {total_measured_configs}/{total_cartesian} measured ({total_games} games), {} Top Joint5 {:.2} [{:.2}, {:.2}].", headline_board.label(), best.j_mean, best.j_ci90[0], best.j_ci90[1]),
            "keyDiscoveries": best_by_board,
            "nextOpportunities": [
                if status == "complete" {
                    format!("All {total_cartesian} selected permutations converged to cap N={max_cell_n}.")
                } else {
                    format!("Weighted-random sampling ({:.0}% frontier / {:.0}% tempered equalization) streaming into v9-sweep.sqlite.", alpha * 100.0, (1.0 - alpha) * 100.0)
                }
            ],
        });

        let mut all_loops = raw_other_loops.to_vec();
        all_loops.push(loop5_entry);
        let loops_payload = serde_json::json!({
            "schemaVersion": 2,
            "updatedAt": now_iso,
            "loops": all_loops,
        });

        let canonical_meta_cfg = space.canonical_sweep_config_for_meta();
        let mut meta_entries: Vec<(&str, String)> = vec![
            ("schemaVersion", "3".to_owned()),
            ("epoch", "v9-bayesian".to_owned()),
            ("model", cfg.model_label.clone()),
            ("generatedAt", now_iso.clone()),
            ("configUpdatedAt", sweep_cfg.updated_at.clone()),
            ("headlineBoard", headline_board.as_str().to_owned()),
            ("totalCartesianConfigs", total_cartesian.to_string()),
            (
                "standardPlayCoherentPassing",
                headline_passing_len.to_string(),
            ),
            ("bayesianRunJson", bayesian_run.to_string()),
            ("sweepStatusJson", sweep_status.to_string()),
            (
                "activeSweepConfigJson",
                serde_json::to_string(&canonical_meta_cfg)?,
            ),
            ("featurePlanJson", serde_json::to_string(fp)?),
            ("bggGradByPJson", serde_json::to_string(bgg_grad_by_p)?),
            ("cohortIdsJson", serde_json::to_string(cohort_ids)?),
        ];
        if let Some(model) = cqr_model {
            meta_entries.push(("cqrModelFingerprint", model.fingerprint()));
        }

        // Build `target_curves` SQLite rows for Top-250 configs per active board + Top-400 multi-target configs
        let mut curve_persist_set: HashSet<usize> = HashSet::new();
        for &bd in active_boards {
            let mut bd_stats: Vec<&CfgStat> = to_persist
                .iter()
                .copied()
                .filter(|s| pool[s.ci].board == bd)
                .collect();
            bd_stats.sort_by(|a, b| b.j_mean.total_cmp(&a.j_mean));
            for s in bd_stats.into_iter().take(250) {
                curve_persist_set.insert(s.ci);
            }
        }
        let mut multi_target_stats: Vec<&CfgStat> = to_persist
            .iter()
            .copied()
            .filter(|s| {
                target_opts[s.ci].distinct_targets_measured >= 2
                    && !curve_persist_set.contains(&s.ci)
            })
            .collect();
        multi_target_stats.sort_by(|a, b| b.j_mean.total_cmp(&a.j_mean));
        for s in multi_target_stats.into_iter().take(400) {
            curve_persist_set.insert(s.ci);
        }
        let mut curve_cis: Vec<usize> = curve_persist_set.into_iter().collect();
        curve_cis.sort_unstable();
        let missing_curve_cis: Vec<usize> = curve_cis
            .iter()
            .copied()
            .filter(|ci| !materialized_curves.contains_key(ci))
            .collect();
        if !missing_curve_cis.is_empty() {
            materialized_curves.extend(materialize_and_reconcile(&missing_curve_cis));
        }
        let mut sqlite_target_curves: Vec<SqliteTargetCurveRow> =
            Vec::with_capacity(curve_cis.len() * 5 * ((t_max - t_min + 1) as usize));
        for ci in curve_cis {
            let c = &pool[ci];
            let topt = &target_opts[ci];
            let Some(curves) = materialized_curves.get(&ci) else {
                continue;
            };
            for (pi, &p) in PLAYERS.iter().enumerate() {
                let opt_t = topt.optimal[p];
                for pt in &curves[pi] {
                    sqlite_target_curves.push(SqliteTargetCurveRow {
                        config_key: c.key.clone(),
                        players: p as i32,
                        target: i32::from(pt.target),
                        n: pt.n as i32,
                        is_opt: i32::from(pt.target == opt_t),
                        pm: round_n(pt.pm, 100.0),
                        se: round_n(pt.se, 100.0),
                        ci90_lo: round_n(pt.ci90[0], 100.0),
                        ci90_hi: round_n(pt.ci90[1], 100.0),
                        turns: round_n(pt.turns, 100.0),
                        p95: round_n(pt.p95, 100.0),
                        sd_pct: round_n(pt.sd_pct, 100.0),
                        skill: round_n(pt.skill, 100.0),
                        pacing: round_n(pt.pacing, 100.0),
                        arc: round_n(pt.arc, 100.0),
                        fairness: round_n(pt.fairness, 100.0),
                        loss_pct: round_n(pt.loss_pct, 100.0),
                        p_ok: round_n(pt.p_ok, 1000.0),
                        bgg_delta: round_n(pt.bgg_delta, 10000.0),
                        joint_p: round_n(pt.joint_p, 100.0),
                    });
                }
            }
        }

        let turns_fits = &hier_results[MetricId::Turns.index()].per_p_fits;
        let turns_beta_by_p: [Vec<f64>; 5] =
            std::array::from_fn(|pi| turns_fits[pi].beta.clone());
        let turns_n_obs = turns_fits.iter().map(|f| f.n_obs).min().unwrap_or(0);

        let plan_out = SnapshotPlan {
            is_lazy_mode,
            feature_plan: fp_owned,
            frontier_by_board,
            measured_equal_by_board,
            all_exact_by_board,
            unmeas_board_count,
            u_eff_by_board,
            avg_unmeas_equal_w,
            measured_keys_by_board,
            d_opt_cov,
            d_opt_dim,
            turns_beta_by_p,
            turns_n_obs,
            has_any_eligible,
        };
        Ok((
            meta_entries,
            sqlite_config_rows,
            surrogate_rows,
            sqlite_target_curves,
            loops_payload,
            sweep_status,
            prep_ms,
            fit_ms,
            t25_ms,
            t3_ms,
            t4_ms,
            json_ms,
            is_lazy_mode,
            pool.len(),
            total_measured_configs,
            total_cartesian,
            measured_by_board,
            headline_board,
            best.j_mean,
            best.j_ci90,
            frontier_width_mean,
            pareto_hv,
            pool[best.ci].id.clone(),
            plan_out,
        ))
        })?;

        let t_sql = Instant::now();
        let pub_summary = sqlite_writer
            .publish_snapshot(
                &meta_entries,
                &sqlite_config_rows,
                &surrogate_rows,
                &sqlite_target_curves,
                true,
            )
            .await?;
        let seq = pub_summary.seq;

        if !cfg.dry_run {
            atomic_write_json_value(&cfg.loops_path, &loops_payload)?;
            atomic_write_json_value(&cfg.sweep_status_path, &sweep_status)?;
        }

        let sql_ms = t_sql.elapsed().as_secs_f64() * 1000.0;
        let ms = t_snap.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "[iter {iteration}] RUST sqlite publish #{seq} ({status}, {}, pool={pool_len}, rows={}, dirty={}/{}, models={}) in {ms:.0}ms (prep={prep_ms:.0}ms[fit={fit_ms:.0} t25={t25_ms:.0} t3={t3_ms:.0} aud={t4_ms:.0}] json={json_ms:.0}ms sql={sql_ms:.0}ms) | meas={total_measured_configs}/{total_cartesian} (O:{} PM18:{} PM9:{}) | games={total_games} | {} Top5={best_j_mean:.2} [{:.2},{:.2}] | CI90w={frontier_width_mean:.2} | HV={pareto_hv:.1} | Best={best_id}",
            if is_lazy_mode { "LAZY" } else { "EXACT" },
            sqlite_config_rows.len(),
            pub_summary.dirty_configs,
            sqlite_config_rows.len(),
            surrogate_rows.len(),
            measured_by_board[&BoardId::Open],
            measured_by_board[&BoardId::Pm18],
            measured_by_board[&BoardId::Pm9],
            headline_board.label(),
            best_j_ci90[0],
            best_j_ci90[1],
        );

        Ok(plan_out)
    }

    if cfg.dry_run {
        let mut sqlite_writer = SweepSqliteWriter::open(&cfg.sqlite_path).await?;
        let run_meta = lablife_lab::RunMetadata::capture(
            "lablife-az bayes-explore --dry-run",
            &serde_json::to_string(&sweep_cfg).unwrap_or_default(),
            None,
            None,
        );
        sqlite_writer.record_run_metadata(&run_meta).await?;
        let _ = compute_and_publish(
            &prep_pool,
            "running",
            cfg,
            &sweep_cfg,
            &space,
            &board_weights,
            &measured,
            &mut carry_over_by_board,
            &cohort_deck,
            &cohort_ids,
            cqr_model.as_deref(),
            &bgg_grad_by_p,
            &mut sqlite_writer,
            &raw_other_loops,
            &mut convergence_history,
            iteration,
            total_games,
            total_leaves,
            last_evals_per_sec,
            last_games_per_sec,
            &last_batch_summary,
            last_config_warning.as_deref(),
        )
        .await?;
        sqlite_writer.close(true).await;
        let sz_mb = (std::fs::metadata(&cfg.sqlite_path)?.len() as f64) / (1024.0 * 1024.0);
        eprintln!(
            "[rust-bayes-explore] Dry-run SQLite published cleanly to {} ({sz_mb:.2} MB, {} Cartesian configs, dim={}).",
            cfg.sqlite_path.display(),
            space.total_configs,
            space.feature_plan.dim
        );
        return Ok(());
    }

    let stop_flag = Arc::new(AtomicBool::new(false));
    spawn_shutdown_signal_listener(Arc::clone(&stop_flag))?;

    // Spawn a dedicated non-blocking background publisher thread owning its own Tokio runtime,
    // `SweepSqliteWriter`, 2-thread `prep_pool`, and delta-updated `measured_pub` map so the
    // Metal GPU pipeline NEVER stalls waiting on surrogate refits or SQLite commits!
    let (pub_tx, pub_rx) = std::sync::mpsc::channel::<PubCmd>();
    let (plan_tx, plan_rx) = std::sync::mpsc::channel::<Result<SnapshotPlan>>();
    let cfg_bg = cfg.clone();
    let mut measured_bg = measured.clone();
    let pub_handle = std::thread::Builder::new()
        .name("labyrinth-bayes-publisher".to_owned())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    let _ = plan_tx.send(Err(anyhow!("publisher tokio runtime: {e}")));
                    return;
                }
            };
            rt.block_on(async move {
                let mut sqlite_writer = match SweepSqliteWriter::open(&cfg_bg.sqlite_path).await {
                    Ok(w) => w,
                    Err(e) => {
                        let _ = plan_tx.send(Err(e));
                        return;
                    }
                };
                let run_meta = lablife_lab::RunMetadata::capture(
                    "lablife-az bayes-explore",
                    &cfg_bg.model_label,
                    None,
                    None,
                );
                if let Err(e) = sqlite_writer.record_run_metadata(&run_meta).await {
                    let _ = plan_tx.send(Err(e));
                    return;
                }
                let mut last_grad_key = initial_grad_key;
                while let Ok(cmd) = pub_rx.recv() {
                    match cmd {
                        PubCmd::Shutdown => break,
                        PubCmd::Publish(req) => {
                            let PubRequest {
                                status,
                                sweep_cfg,
                                space,
                                board_weights,
                                delta_cells,
                                iteration,
                                total_games,
                                total_leaves,
                                last_evals_per_sec,
                                last_games_per_sec,
                                last_batch_summary,
                                last_config_warning,
                            } = *req;
                            let grad_key = (sweep_cfg.updated_at.clone(), space.total_configs);
                            if grad_key != last_grad_key {
                                match compute_bgg_gradients(
                                    &space,
                                    &cohort_deck,
                                    cqr_model.as_deref(),
                                ) {
                                    Ok(g) => {
                                        bgg_grad_by_p = g;
                                        last_grad_key = grad_key;
                                    }
                                    Err(e) => {
                                        let _ = plan_tx.send(Err(e));
                                        break;
                                    }
                                }
                            }
                            for c in delta_cells {
                                record_cell(&mut measured_bg, c);
                            }
                            let res = compute_and_publish(
                                &prep_pool,
                                status,
                                &cfg_bg,
                                &sweep_cfg,
                                &space,
                                &board_weights,
                                &measured_bg,
                                &mut carry_over_by_board,
                                &cohort_deck,
                                &cohort_ids,
                                cqr_model.as_deref(),
                                &bgg_grad_by_p,
                                &mut sqlite_writer,
                                &raw_other_loops,
                                &mut convergence_history,
                                iteration,
                                total_games,
                                total_leaves,
                                last_evals_per_sec,
                                last_games_per_sec,
                                &last_batch_summary,
                                last_config_warning.as_deref(),
                            )
                            .await;
                            if plan_tx.send(res).is_err() {
                                break;
                            }
                        }
                    }
                }
                sqlite_writer.close(true).await;
            });
        })
        .context("spawn background publisher thread")?;

    let mut publish_in_flight = false;
    let mut pending_pub_deltas: Vec<CellOutput> = Vec::new();
    let mut in_flight_pub_deltas: Vec<CellOutput> = Vec::new();
    // Cells whose Phase-1 Sym scout finished since the last `plan` refresh: hold them from
    // graduating to Phase-2 Ec/Cp/Mix until the surrogate has actually scored their Sym result!
    let mut pending_scout_refresh: HashSet<String> = HashSet::new();
    let mut newly_measured_rule_keys: HashSet<String> = HashSet::new();
    let unlimited_games = cfg.max_games == 0;

    // Initial synchronous startup publish before batch #1
    pub_tx
        .send(PubCmd::Publish(Box::new(PubRequest {
            status: "running",
            sweep_cfg: sweep_cfg.clone(),
            space: space.clone(),
            board_weights: board_weights.clone(),
            delta_cells: Vec::new(),
            iteration,
            total_games,
            total_leaves,
            last_evals_per_sec,
            last_games_per_sec,
            last_batch_summary: last_batch_summary.clone(),
            last_config_warning: last_config_warning.clone(),
        })))
        .map_err(|_| anyhow!("publisher thread exited unexpectedly on startup"))?;
    let mut plan = plan_rx
        .recv()
        .map_err(|_| anyhow!("publisher thread dropped startup plan"))??;

    let mut next_submit_id = iteration;
    let mut in_flight: std::collections::VecDeque<InFlightBatch> = std::collections::VecDeque::new();
    let mut batches_since_publish: u64 = 0;
    let priority_requests_path = cfg.sweep_config_path.with_file_name("priority-requests.json");

    while (!stop_flag.load(Ordering::SeqCst)
        && iteration < cfg.max_iterations
        && (unlimited_games || total_games < cfg.max_games))
        || !in_flight.is_empty()
    {
        // Non-blocking harvest of any completed background publish (retry on transient SQLite error!)
        while let Ok(res) = plan_rx.try_recv() {
            publish_in_flight = false;
            match res {
                Ok(next_plan) => {
                    plan = next_plan;
                    in_flight_pub_deltas.clear();
                    pending_scout_refresh.clear();
                    newly_measured_rule_keys.clear();
                }
                Err(err) => {
                    eprintln!(
                        "[rust-bayes-explore] WARNING: background publish failed ({err}); retaining {} deltas for next retry",
                        in_flight_pub_deltas.len()
                    );
                    let mut restored = std::mem::take(&mut in_flight_pub_deltas);
                    restored.append(&mut pending_pub_deltas);
                    pending_pub_deltas = restored;
                }
            }
        }

        if maybe_reload(
            &mut sweep_cfg,
            &mut sweep_mtime,
            &mut space,
            &mut board_weights,
            &mut last_config_warning,
        ) {
            if publish_in_flight {
                match plan_rx.recv() {
                    Ok(Ok(_)) => {
                        in_flight_pub_deltas.clear();
                        pending_scout_refresh.clear();
                        newly_measured_rule_keys.clear();
                    }
                    Ok(Err(err)) => {
                        eprintln!(
                            "[rust-bayes-explore] WARNING: background publish failed during reload ({err}); retaining {} deltas for next retry",
                            in_flight_pub_deltas.len()
                        );
                        let mut restored = std::mem::take(&mut in_flight_pub_deltas);
                        restored.append(&mut pending_pub_deltas);
                        pending_pub_deltas = restored;
                    }
                    Err(_) => return Err(anyhow!("publisher thread dropped plan during reload")),
                }
                publish_in_flight = false;
            }
            last_batch_summary = format!(
                "Applied updated Sweep Designer config ({} configs)",
                space.total_configs
            );
            pub_tx
                .send(PubCmd::Publish(Box::new(PubRequest {
                    status: "running",
                    sweep_cfg: sweep_cfg.clone(),
                    space: space.clone(),
                    board_weights: board_weights.clone(),
                    delta_cells: std::mem::take(&mut pending_pub_deltas),
                    iteration,
                    total_games,
                    total_leaves,
                    last_evals_per_sec,
                    last_games_per_sec,
                    last_batch_summary: last_batch_summary.clone(),
                    last_config_warning: last_config_warning.clone(),
                })))
                .map_err(|_| anyhow!("publisher thread exited during reload"))?;
            plan = plan_rx
                .recv()
                .map_err(|_| anyhow!("publisher thread dropped reloaded plan"))??;
            batches_since_publish = 0;
        }

        let has_priority =
            has_pending_priority_requests(&priority_requests_path, &measured, sweep_cfg.sampler.max_cell_n);
        if !plan.has_any_eligible && !has_priority && in_flight.is_empty() {
            if publish_in_flight {
                match plan_rx.recv() {
                    Ok(Ok(_)) => {
                        in_flight_pub_deltas.clear();
                        pending_scout_refresh.clear();
                        newly_measured_rule_keys.clear();
                    }
                    Ok(Err(err)) => {
                        eprintln!(
                            "[rust-bayes-explore] WARNING: background publish failed on complete ({err}); retaining {} deltas for final publish",
                            in_flight_pub_deltas.len()
                        );
                        let mut restored = std::mem::take(&mut in_flight_pub_deltas);
                        restored.append(&mut pending_pub_deltas);
                        pending_pub_deltas = restored;
                    }
                    Err(_) => return Err(anyhow!("publisher thread dropped plan on complete")),
                }
                publish_in_flight = false;
            }
            pub_tx
                .send(PubCmd::Publish(Box::new(PubRequest {
                    status: "complete",
                    sweep_cfg: sweep_cfg.clone(),
                    space: space.clone(),
                    board_weights: board_weights.clone(),
                    delta_cells: std::mem::take(&mut pending_pub_deltas),
                    iteration,
                    total_games,
                    total_leaves,
                    last_evals_per_sec,
                    last_games_per_sec,
                    last_batch_summary: last_batch_summary.clone(),
                    last_config_warning: last_config_warning.clone(),
                })))
                .map_err(|_| anyhow!("publisher thread exited on complete"))?;
            plan = plan_rx
                .recv()
                .map_err(|_| anyhow!("publisher thread dropped complete plan"))??;
            if !cfg.continuous {
                break;
            }
            while !stop_flag.load(Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                if has_pending_priority_requests(
                    &priority_requests_path,
                    &measured,
                    sweep_cfg.sampler.max_cell_n,
                ) {
                    break;
                }
                if maybe_reload(
                    &mut sweep_cfg,
                    &mut sweep_mtime,
                    &mut space,
                    &mut board_weights,
                    &mut last_config_warning,
                ) {
                    pub_tx
                        .send(PubCmd::Publish(Box::new(PubRequest {
                            status: "running",
                            sweep_cfg: sweep_cfg.clone(),
                            space: space.clone(),
                            board_weights: board_weights.clone(),
                            delta_cells: std::mem::take(&mut pending_pub_deltas),
                            iteration,
                            total_games,
                            total_leaves,
                            last_evals_per_sec,
                            last_games_per_sec,
                            last_batch_summary: last_batch_summary.clone(),
                            last_config_warning: last_config_warning.clone(),
                        })))
                        .map_err(|_| anyhow!("publisher thread exited on idle reload"))?;
                    plan = plan_rx
                        .recv()
                        .map_err(|_| anyhow!("publisher thread dropped idle reload plan"))??;
                    batches_since_publish = 0;
                    break;
                }
            }
            continue;
        }

        let Some(eng) = engine.as_mut() else {
            return Err(anyhow!("engine missing in non-dry-run mode"));
        };

        let collect_in_flight_keys = |q: &std::collections::VecDeque<InFlightBatch>,
                                      extra: Option<&HashSet<String>>|
         -> HashSet<String> {
            let mut out = HashSet::new();
            for b in q {
                out.extend(b.sem_keys.iter().cloned());
            }
            if let Some(ex) = extra {
                out.extend(ex.iter().cloned());
            }
            out
        };

        // 1. Ensure we have an active batch running in the persistent GPU fiber pool
        let curr_batch = if let Some(b) = in_flight.pop_front() {
            b
        } else {
            next_submit_id += 1;
            let priority_reqs = load_priority_requests(&priority_requests_path);
            let active_keys = collect_in_flight_keys(&in_flight, None);
            let built = build_batch_from_plan(
                next_submit_id,
                &plan,
                &sweep_cfg,
                &space,
                &board_weights,
                &measured,
                &active_keys,
                &pending_scout_refresh,
                &newly_measured_rule_keys,
                &priority_reqs,
            );
            if built.tasks.is_empty() {
                plan.has_any_eligible = false;
                continue;
            }
            eprintln!("[rust-bayes-explore] {}", built.summary);
            let pending = match eng.submit_batch(next_submit_id, &built.tasks) {
                Ok(p) => {
                    for t in &built.tasks {
                        newly_measured_rule_keys.insert(rule_only_key(&t.axes));
                    }
                    p
                }
                Err(resp) => {
                    return Err(anyhow!(
                        "batch #{next_submit_id} submit failed: {}",
                        resp.error.unwrap_or_default()
                    ));
                }
            };
            InFlightBatch {
                batch_id: next_submit_id,
                summary: built.summary,
                sem_keys: built.sem_keys,
                pending,
            }
        };

        // 2. Deep streaming ring pipelining: keep up to 3 pipelined batches (~3,000 games) queued
        // behind `curr_batch` (~4,000 games total > 2,048 active fiber slots) so `StreamingQueue`
        // NEVER runs dry and workers NEVER hit a tail-drain collapse (`2000 -> 1` fibers)!
        let max_pipelined_ahead: usize = 3;
        while !stop_flag.load(Ordering::SeqCst)
            && next_submit_id < cfg.max_iterations
            && (unlimited_games || total_games < cfg.max_games)
            && (plan.has_any_eligible
                || has_pending_priority_requests(
                    &priority_requests_path,
                    &measured,
                    sweep_cfg.sampler.max_cell_n,
                ))
            && in_flight.len() < max_pipelined_ahead
        {
            let candidate_id = next_submit_id + 1;
            let priority_reqs = load_priority_requests(&priority_requests_path);
            let active_keys = collect_in_flight_keys(&in_flight, Some(&curr_batch.sem_keys));
            let built_next = build_batch_from_plan(
                candidate_id,
                &plan,
                &sweep_cfg,
                &space,
                &board_weights,
                &measured,
                &active_keys,
                &pending_scout_refresh,
                &newly_measured_rule_keys,
                &priority_reqs,
            );
            if built_next.tasks.is_empty() {
                break;
            }
            next_submit_id = candidate_id;
            eprintln!("[rust-bayes-explore] [pipelined] {}", built_next.summary);
            match eng.submit_batch(next_submit_id, &built_next.tasks) {
                Ok(pending_next) => {
                    for t in &built_next.tasks {
                        newly_measured_rule_keys.insert(rule_only_key(&t.axes));
                    }
                    in_flight.push_back(InFlightBatch {
                        batch_id: next_submit_id,
                        summary: built_next.summary,
                        sem_keys: built_next.sem_keys,
                        pending: pending_next,
                    });
                }
                Err(resp) => {
                    eprintln!(
                        "[rust-bayes-explore] Warning: pipelined batch #{next_submit_id} skipped: {}",
                        resp.error.unwrap_or_default()
                    );
                    break;
                }
            }
        }

        // 3. Finish `curr_batch` (non-blocking for `in_flight`!)
        let resp = eng.finish_batch(curr_batch.pending);
        if !resp.ok {
            return Err(anyhow!(
                "batch #{} failed: {}",
                curr_batch.batch_id,
                resp.error.unwrap_or_default()
            ));
        }
        iteration = curr_batch.batch_id;
        last_batch_summary = curr_batch.summary;
        total_games = resp.total_games_run;
        total_leaves = resp.total_leaves_run;
        last_evals_per_sec = resp.evals_per_sec;
        last_games_per_sec = resp.games_per_sec;
        for c in resp.cells {
            let p_c = c.row.players.clamp(2, 6);
            let sk = semantic_cell_key(&c.row.axes, p_c, c.row.target);
            let (sym_n, ec_n, _) = cell_match_counts(&c);
            if sym_n > 0 && ec_n == 0 {
                pending_scout_refresh.insert(sk);
            }
            newly_measured_rule_keys.insert(rule_only_key(&c.row.axes));
            pending_pub_deltas.push(c.clone());
            record_cell(&mut measured, c);
        }
        prune_fulfilled_priority_requests(
            &priority_requests_path,
            &measured,
            sweep_cfg.sampler.max_cell_n,
        );
        batches_since_publish += 1;

        // Harvest any background publish that finished while this GPU batch was running!
        while let Ok(res) = plan_rx.try_recv() {
            publish_in_flight = false;
            match res {
                Ok(next_plan) => {
                    plan = next_plan;
                    in_flight_pub_deltas.clear();
                    pending_scout_refresh.clear();
                    newly_measured_rule_keys.clear();
                }
                Err(err) => {
                    eprintln!(
                        "[rust-bayes-explore] WARNING: background publish failed ({err}); retaining {} deltas for next retry",
                        in_flight_pub_deltas.len()
                    );
                    let mut restored = std::mem::take(&mut in_flight_pub_deltas);
                    restored.append(&mut pending_pub_deltas);
                    pending_pub_deltas = restored;
                }
            }
        }

        let reloaded = maybe_reload(
            &mut sweep_cfg,
            &mut sweep_mtime,
            &mut space,
            &mut board_weights,
            &mut last_config_warning,
        );
        let stopping_now = (stop_flag.load(Ordering::SeqCst)
            || iteration >= cfg.max_iterations
            || (!unlimited_games && total_games >= cfg.max_games))
            && in_flight.is_empty();
        let publish_cadence = adaptive_publish_cadence(measured.len());
        let has_prio_now = has_pending_priority_requests(
            &priority_requests_path,
            &measured,
            sweep_cfg.sampler.max_cell_n,
        );

        if reloaded || stopping_now {
            if publish_in_flight {
                publish_in_flight = false;
                match plan_rx.recv() {
                    Ok(Ok(_)) => {
                        in_flight_pub_deltas.clear();
                    }
                    Ok(Err(err)) => {
                        eprintln!(
                            "[rust-bayes-explore] WARNING: prior bg publish failed before sync ({err})"
                        );
                        let mut restored = std::mem::take(&mut in_flight_pub_deltas);
                        restored.append(&mut pending_pub_deltas);
                        pending_pub_deltas = restored;
                    }
                    Err(_) => return Err(anyhow!("publisher thread dropped plan on sync")),
                }
            }
            let next_status = if stop_flag.load(Ordering::SeqCst) && in_flight.is_empty() {
                "paused"
            } else {
                "running"
            };
            pub_tx
                .send(PubCmd::Publish(Box::new(PubRequest {
                    status: next_status,
                    sweep_cfg: sweep_cfg.clone(),
                    space: space.clone(),
                    board_weights: board_weights.clone(),
                    delta_cells: std::mem::take(&mut pending_pub_deltas),
                    iteration,
                    total_games,
                    total_leaves,
                    last_evals_per_sec,
                    last_games_per_sec,
                    last_batch_summary: last_batch_summary.clone(),
                    last_config_warning: last_config_warning.clone(),
                })))
                .map_err(|_| anyhow!("publisher thread exited on sync"))?;
            plan = plan_rx
                .recv()
                .map_err(|_| anyhow!("publisher thread dropped sync plan"))??;
            pending_scout_refresh.clear();
            newly_measured_rule_keys.clear();
            batches_since_publish = 0;
        } else if !stop_flag.load(Ordering::SeqCst)
            && !publish_in_flight
            && (batches_since_publish >= publish_cadence || has_prio_now)
        {
            // Fire-and-forget onto the background publisher thread: GPU keeps running at 100%!
            in_flight_pub_deltas = std::mem::take(&mut pending_pub_deltas);
            pub_tx
                .send(PubCmd::Publish(Box::new(PubRequest {
                    status: "running",
                    sweep_cfg: sweep_cfg.clone(),
                    space: space.clone(),
                    board_weights: board_weights.clone(),
                    delta_cells: in_flight_pub_deltas.clone(),
                    iteration,
                    total_games,
                    total_leaves,
                    last_evals_per_sec,
                    last_games_per_sec,
                    last_batch_summary: last_batch_summary.clone(),
                    last_config_warning: last_config_warning.clone(),
                })))
                .map_err(|_| anyhow!("publisher thread exited unexpectedly"))?;
            publish_in_flight = true;
            batches_since_publish = 0;
        }
    }

    if publish_in_flight {
        let _ = plan_rx.recv();
    }
    let _ = pub_tx.send(PubCmd::Shutdown);
    let _ = pub_handle.join();
    if let Some(eng) = engine.as_ref() {
        eng.flush_and_compact();
    }
    Ok(())
}

struct BuiltBatch {
    tasks: Vec<BayesTaskInput>,
    sem_keys: HashSet<String>,
    summary: String,
}

#[allow(clippy::too_many_arguments)]
fn build_batch_from_plan(
    batch_num: u64,
    plan: &SnapshotPlan,
    sweep_cfg: &SweepConfig,
    space: &CartesianSpace,
    board_weights: &HashMap<BoardId, f64>,
    measured: &BTreeMap<String, CellOutput>,
    in_flight_sem_keys: &HashSet<String>,
    pending_scout_refresh: &HashSet<String>,
    newly_measured_rule_keys: &HashSet<String>,
    priority_requests: &[PriorityRequest],
) -> BuiltBatch {
    let mut rng = Mulberry32::new(
        0x51a7_beefu32 ^ ((batch_num as u32).wrapping_mul(1_597_334_677)),
    );
    let max_cell_n = sweep_cfg.sampler.max_cell_n;
    let prio_cap = max_cell_n.clamp(120, 360);
    let target_batch_games = sweep_cfg.sampler.batch_games;
    let alpha = sweep_cfg.sampler.frontier_alpha.clamp(0.0, 1.0);
    let mut tasks: Vec<BayesTaskInput> = Vec::new();
    let mut seen_sem: HashSet<String> = HashSet::new();
    let mut planned_eff_games = 0usize;
    let mut priority_count = 0usize;
    let mut picked_by_board: HashMap<BoardId, usize> =
        BoardId::ALL.into_iter().map(|b| (b, 0)).collect();
    let mut cov_eff = plan.d_opt_cov.clone();
    let d_opt_dim = plan.d_opt_dim;

    // 0. Drain any on-demand "Test on GPU" priority requests from LLLab (`priority-requests.json`)
    for req in priority_requests.iter().take(24) {
        let p = req.players.clamp(2, 6);
        let target = req.target.clamp(3, 50);
        let sk = semantic_cell_key(&req.axes, p, target);
        if in_flight_sem_keys.contains(&sk) || !seen_sem.insert(sk.clone()) {
            continue;
        }
        let bsz = block_size_for_players(p);
        let req_n = req.min_games.clamp(4, prio_cap).div_ceil(bsz) * bsz;
        let existing = measured.get(&sk);
        let (cur_sym, cur_ec, cur_cp) = existing.map_or((0, 0, 0), cell_match_counts);
        let cur_pol0 = existing.map_or(0, |e| e.uncertainty.pol0_games);
        if cur_ec >= req_n {
            continue;
        }
        let next_sym = cur_sym.max(req_n);
        let next_ec = cur_ec.max(req_n);
        let next_cp = cur_cp.max(req_n);
        let next_pol0 = cur_pol0;
        let add_sym = next_sym.saturating_sub(cur_sym);
        let add_ec = next_ec.saturating_sub(cur_ec);
        let add_cp = if p == 2 {
            next_cp.saturating_sub(cur_cp)
        } else {
            0
        };
        let add_pol0 = next_pol0.saturating_sub(cur_pol0);
        let eff_g = add_sym + add_ec + add_cp + add_pol0.div_ceil(24);
        let bd = BoardId::from_str_opt(&req.axes.board).unwrap_or(BoardId::Open);
        tasks.push(BayesTaskInput {
            id: existing.map_or_else(
                || format!("v9-prio-{}-{p}p-t{target}-{}", req.axes.board, fnv1a_32(&sk)),
                |e| e.row.id.clone(),
            ),
            label: existing.map_or_else(
                || format!("{} · {p}P @ {target} pts (GPU Verify)", req.axes.board),
                |e| e.row.label.clone(),
            ),
            axes: req.axes.clone(),
            players: p,
            target,
            add_games: 0,
            target_n: None,
            target_n_sym: Some(next_sym),
            target_n_ec: Some(next_ec),
            target_n_cp: Some(next_cp),
            target_n_pol0: Some(next_pol0),
        });
        if d_opt_dim > 0 && cov_eff.len() == d_opt_dim * d_opt_dim {
            let row_t = eval_feature_sparse_for_cell(&plan.feature_plan, &req.axes, p, target);
            sherman_morrison_update(&mut cov_eff, &row_t, d_opt_dim, 0.35);
        }
        *picked_by_board.entry(bd).or_insert(0) += eff_g;
        planned_eff_games += eff_g;
        priority_count += 1;
    }

    let mut try_add = |c: &GridConfig,
                       p: usize,
                       target: i16,
                       p_ok: f64,
                       is_frontier: bool,
                       cov_mut: &mut [f64]|
     -> usize {
        let sk = semantic_cell_key(&c.axes, p, target);
        if in_flight_sem_keys.contains(&sk) || !seen_sem.insert(sk.clone()) {
            return 0;
        }
        let bsz = block_size_for_players(p);
        let cap_p = cap_for_players(max_cell_n, p);
        let existing = measured.get(&sk);
        let (cur_sym, cur_ec, cur_cp) = existing.map_or((0, 0, 0), cell_match_counts);
        let cur_pol0 = existing.map_or(0, |e| e.uncertainty.pol0_games);

        let (next_sym, next_ec, next_cp, next_pol0) = if cur_sym == 0 {
            // Phase 1: Sym-first micro-scout (3 exact 32-sim Sym games across 2P..=6P; zero pol0 waste)
            (SYM_SCOUT_N.min(cap_p), 0, 0, POL0_PROXY_TARGET_N)
        } else if cur_ec == 0 {
            // Phase 2 gate: never graduate a freshly scouted cell before the surrogate has scored it,
            // and never waste Ec/Cp/Mix skill games on a player count already failing Sym hard gates!
            if pending_scout_refresh.contains(&sk) || p_ok < SYM_SCOUT_GATE_THRESHOLD {
                return 0;
            }
            let init_n = INIT_SKILL_STEP_N[p].min(cap_p);
            let _ = is_frontier;
            (
                cur_sym.max(init_n),
                init_n,
                init_n,
                cur_pol0,
            )
        } else {
            // Phase 3: Grow Ec/Mix toward cap_p while Neyman-tapering Sym & 2P Cp above 48
            let step = if cur_ec < 24 {
                12
            } else if cur_ec < 60 {
                24
            } else {
                30
            };
            let next_ec = cap_p.min((cur_ec + step).div_ceil(bsz) * bsz);
            if next_ec <= cur_ec {
                return 0;
            }
            let taper = if next_ec <= 48 {
                next_ec
            } else {
                (48 + (next_ec - 48) / 3).div_ceil(bsz) * bsz
            };
            let next_sym = cur_sym.max(taper.min(cap_p));
            let next_cp = if p == 2 {
                cur_cp.max(taper.min(cap_p))
            } else {
                next_ec
            };
            (next_sym, next_ec, next_cp, cur_pol0)
        };

        let add_sym = next_sym.saturating_sub(cur_sym);
        let add_ec = next_ec.saturating_sub(cur_ec);
        let add_cp = if p == 2 {
            next_cp.saturating_sub(cur_cp)
        } else {
            0
        };
        let add_pol0 = next_pol0.saturating_sub(cur_pol0);
        if add_sym == 0 && add_ec == 0 && add_cp == 0 && add_pol0 == 0 {
            return 0;
        }

        // Leaf-weighted effective game cost (`pol0` is ~280x cheaper -> count ~1/24th of a game!)
        let eff_g = add_sym + add_ec + add_cp + add_pol0.div_ceil(24);
        tasks.push(BayesTaskInput {
            id: existing.map_or_else(|| c.id.clone(), |e| e.row.id.clone()),
            label: existing.map_or_else(|| c.label.clone(), |e| e.row.label.clone()),
            axes: c.axes.clone(),
            players: p,
            target,
            add_games: 0,
            target_n: None,
            target_n_sym: Some(next_sym),
            target_n_ec: Some(next_ec),
            target_n_cp: Some(next_cp),
            target_n_pol0: Some(next_pol0),
        });
        if d_opt_dim > 0 && cov_mut.len() == d_opt_dim * d_opt_dim {
            let row_t = eval_feature_sparse_for_cell(&plan.feature_plan, &c.axes, p, target);
            sherman_morrison_update(cov_mut, &row_t, d_opt_dim, 0.35);
        }
        *picked_by_board.entry(c.board).or_insert(0) += eff_g;
        eff_g
    };

    #[allow(clippy::if_not_else)]
    if !plan.is_lazy_mode {
        let mut all_keyed: Vec<(&WeightedCellCandidate, f64)> = Vec::new();
        for &bd in &space.boards {
            let list = &plan.all_exact_by_board[&bd];
            let sum_f: f64 = list.iter().map(|x| x.w_front).sum();
            let sum_e: f64 = list.iter().map(|x| x.w_equal).sum();
            let bw = board_weights.get(&bd).copied().unwrap_or(0.25);
            for cand in list {
                let w = bw
                    * (alpha
                        * if sum_f > 0.0 {
                            cand.w_front / sum_f
                        } else {
                            0.0
                        }
                        + (1.0 - alpha)
                            * if sum_e > 0.0 {
                                cand.w_equal / sum_e
                            } else {
                                0.0
                            });
                if w <= 0.0 {
                    continue;
                }
                let u = rng.next_f64().max(1e-12);
                all_keyed.push((cand, u.ln() / w.max(1e-12)));
            }
        }
        all_keyed.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (cand, _) in all_keyed {
            if planned_eff_games >= target_batch_games {
                break;
            }
            let is_front = cand.w_front > 0.0;
            planned_eff_games +=
                try_add(&cand.cfg, cand.p, cand.target, cand.p_ok, is_front, &mut cov_eff);
        }
    } else {
        // Phase-1 unmeasured scouts run ONLY 3 Sym games (1 match, not 3!), so 2P is actually the
        // CHEAPEST player count to scout (~0.85x leaves vs 4P). Sample `cand_p` uniformly and divide
        // by Phase-1 Sym cost ONCE so `2P` is never mathematically locked out of the 64-way tournament!
        let sym_cost: [f64; 7] = [0.0, 0.0, 0.85, 0.95, 1.00, 1.10, 1.25];
        let sample_p = |r: &mut Mulberry32| -> usize {
            PLAYERS[(r.next_f64() * 5.0).floor().clamp(0.0, 4.0) as usize]
        };

        for &bd in &space.boards {
            let bw = board_weights.get(&bd).copied().unwrap_or(0.25);
            let board_budget = ((target_batch_games as f64 * bw).round() as usize).max(48);
            let front_budget = ((board_budget as f64) * alpha).round() as usize;
            let mut front_added = 0usize;

            let mut f_keyed: Vec<(&WeightedCellCandidate, f64)> = plan.frontier_by_board[&bd]
                .iter()
                .map(|c| (c, rng.next_f64().max(1e-12).ln() / c.w_front.max(1e-12)))
                .collect();
            f_keyed.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (c, _) in f_keyed {
                if front_added >= front_budget {
                    break;
                }
                let g = try_add(&c.cfg, c.p, c.target, c.p_ok, true, &mut cov_eff);
                front_added += g;
                planned_eff_games += g;
            }

            let eq_budget = board_budget.saturating_sub(front_added);
            let mut eq_added = 0usize;
            let mut m_keyed: Vec<(&WeightedCellCandidate, f64)> = plan.measured_equal_by_board[&bd]
                .iter()
                .map(|c| (c, rng.next_f64().max(1e-12).ln() / c.w_equal.max(1e-12)))
                .collect();
            m_keyed.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut m_idx = 0usize;
            let w_m: f64 = plan.measured_equal_by_board[&bd]
                .iter()
                .map(|c| c.w_equal)
                .sum();
            let w_u = 5.0 * (plan.u_eff_by_board[&bd] as f64) * plan.avg_unmeas_equal_w[&bd];
            let p_unmeas = if w_u + w_m > 0.0 {
                w_u / (w_u + w_m)
            } else {
                1.0
            };
            let mut excl = plan.measured_keys_by_board[&bd].clone();
            let mut guard = 0usize;
            while eq_added < eq_budget && guard < 400 {
                guard += 1;
                let pick_u = plan.unmeas_board_count[&bd] > 0
                    && (m_idx >= m_keyed.len() || rng.next_f64() < p_unmeas);
                if pick_u {
                    // Intra-batch Sherman-Morrison D-Optimal 64-candidate leverage tournament!
                    let mut best_cand: Option<(GridConfig, usize, i16, f64)> = None;
                    let mut tourney_seen: HashSet<String> = HashSet::with_capacity(64);
                    for _ in 0..64 {
                        let Some(cand_cfg) = space.sample_unmeasured(bd, &excl, &mut rng) else {
                            break;
                        };
                        if newly_measured_rule_keys.contains(&rule_only_key(&cand_cfg.axes))
                            || !tourney_seen.insert(cand_cfg.key.clone())
                        {
                            continue;
                        }
                        let cand_p = sample_p(&mut rng);
                        // Scout each unmeasured config at its OWN rule-aware turns~=46 target (from
                        // the fitted turns surrogate, falling back to rule-aware auto-targets on cold
                        // start) so D-optimal scouting exercises non-zero `z_p` & `Rule x z_p` slopes
                        // and avoids pruning slow/fast rules at an inappropriate canonical target.
                        let cand_t = if plan.turns_n_obs >= 12
                            && plan.turns_beta_by_p[cand_p - 2].len() == plan.feature_plan.dim
                        {
                            let base = precompute_rule_base(&plan.feature_plan, &cand_cfg.axes);
                            let beta = &plan.turns_beta_by_p[cand_p - 2];
                            let mut best_t = space.target_range.min;
                            let mut best_err = f64::INFINITY;
                            for t in space.target_range.min..=space.target_range.max {
                                let r_t = eval_feature_sparse_from_base(
                                    &plan.feature_plan,
                                    &base,
                                    cand_p,
                                    t,
                                );
                                let mut pred_turns = 0.0_f64;
                                for (&idx, &val) in r_t.idx.iter().zip(r_t.val.iter()) {
                                    pred_turns += beta[usize::from(idx)] * val;
                                }
                                let err = (pred_turns - 46.0).abs();
                                if err < best_err {
                                    best_err = err;
                                    best_t = t;
                                }
                            }
                            best_t
                        } else {
                            resolve_auto_targets(
                                &cand_cfg.axes.turn_order,
                                &cand_cfg.axes.hazards,
                                4,
                            )[cand_p]
                            .clamp(space.target_range.min, space.target_range.max)
                        };
                        let lev = if d_opt_dim > 0 && cov_eff.len() == d_opt_dim * d_opt_dim {
                            let r = eval_feature_sparse_for_cell(
                                &plan.feature_plan,
                                &cand_cfg.axes,
                                cand_p,
                                cand_t,
                            );
                            quad_form_sparse(&cov_eff, &r, d_opt_dim)
                        } else {
                            1.0
                        };
                        // Gentle jitter keeps exploration stochastic while biasing strongly toward max leverage / Sym cost
                        let score = (lev / sym_cost[cand_p]) * (0.85 + 0.30 * rng.next_f64());
                        if best_cand.as_ref().is_none_or(|b| score > b.3) {
                            best_cand = Some((cand_cfg, cand_p, cand_t, score));
                        }
                    }
                    if let Some((c, p, t, _)) = best_cand {
                        excl.insert(c.key.clone());
                        let g = try_add(&c, p, t, 0.5, false, &mut cov_eff);
                        eq_added += g;
                        planned_eff_games += g;
                        continue;
                    }
                    if m_idx >= m_keyed.len() {
                        break;
                    }
                }
                if m_idx < m_keyed.len() {
                    let c = m_keyed[m_idx].0;
                    m_idx += 1;
                    let g = try_add(&c.cfg, c.p, c.target, c.p_ok, false, &mut cov_eff);
                    eq_added += g;
                    planned_eff_games += g;
                } else {
                    break;
                }
            }
        }
    }

    let prio_tag = if priority_count > 0 {
        format!(" +{priority_count} priority")
    } else {
        String::new()
    };
    let summary = format!(
        "Batch #{batch_num}: {} cells{prio_tag} ({planned_eff_games} eff-games: O:{} PM18:{} PM9:{})",
        tasks.len(),
        picked_by_board[&BoardId::Open],
        picked_by_board[&BoardId::Pm18],
        picked_by_board[&BoardId::Pm9]
    );
    BuiltBatch {
        tasks,
        sem_keys: seen_sem,
        summary,
    }
}

struct InFlightBatch {
    batch_id: u64,
    summary: String,
    sem_keys: HashSet<String>,
    pending: PendingBayesBatch,
}

/// Propagates Stage 3's cross-player-count Co-Kriging shift and Stage 4's exact BGG coalition
/// baseline smoothly across the entire 1D target curve using the exact GP correlation kernel
/// `w(dt) = 0.75 + 0.25 * exp(-0.5 * (dt / 4.5)^2)` from `condition_target_curve_1d`.
///
/// Guarantees:
/// - Exact agreement with `PosteriorCell` and `exact_base_bgg` at `t == opt_t` (`w(0) = 1.0`).
/// - Smooth C-infinity propagation into neighboring targets (no 1-point crater or spike at `opt_t`).
fn reconcile_target_curve_with_opt(
    curve: &mut [TargetCurvePoint],
    opt_t: i16,
    pc: &PosteriorCell,
    exact_base_bgg: f64,
) {
    let Some(old_opt) = curve.iter().find(|pt| pt.target == opt_t).cloned() else {
        return;
    };
    let d_pm = pc.pm_mean - old_opt.pm;
    let d_var = pc.se_pm * pc.se_pm - old_opt.se * old_opt.se;
    let d_turns = pc.post_mean[4] - old_opt.turns;
    let d_p95 = pc.post_mean[5] - old_opt.p95;
    let d_sd = pc.post_mean[7] * 100.0 - old_opt.sd_pct;
    let d_sk = pc.point_ai.sk - old_opt.skill;
    let d_pc = pc.point_ai.pc - old_opt.pacing;
    let d_ar = pc.point_ai.ar - old_opt.arc;
    let d_fr = pc.point_ai.fr - old_opt.fairness;
    let d_loss = pc.post_mean[12] * 100.0 - old_opt.loss_pct;
    let d_pok = pc.p_ok - old_opt.p_ok;
    let opt_bgg_delta = old_opt.bgg_delta;
    let bgg_norm_opt = ((exact_base_bgg - 3.0) * 20.0).clamp(0.0, 100.0);
    let inv_2ls2 = 0.5 / (4.5 * 4.5);

    let old_opt_se = old_opt.se.max(1e-6);
    for pt in curve.iter_mut() {
        if pt.target == opt_t {
            pt.pm = pc.pm_mean;
            pt.se = pc.se_pm;
            pt.ci90 = pc.ci90_pm;
            pt.turns = pc.post_mean[4];
            pt.p95 = pc.post_mean[5];
            pt.sd_pct = pc.post_mean[7] * 100.0;
            pt.skill = pc.point_ai.sk;
            pt.pacing = pc.point_ai.pc;
            pt.arc = pc.point_ai.ar;
            pt.fairness = pc.point_ai.fr;
            pt.loss_pct = pc.post_mean[12] * 100.0;
            pt.p_ok = pc.p_ok;
            pt.joint_p = 0.55 * pc.pm_mean + 0.45 * bgg_norm_opt;
        } else {
            let dt = f64::from(pt.target - opt_t);
            let old_pm = pt.pm;
            let old_se = pt.se.max(1e-6);
            // Attenuate off-peak reconciliation by `(old_se / old_opt_se).min(1.0)` so directly
            // measured high-N off-peak targets aren't distorted or collapsed by an unmeasured `opt_t`!
            let w_raw = 0.75 + 0.25 * (-dt * dt * inv_2ls2).exp();
            let w = w_raw * (old_se / old_opt_se).min(1.0);
            pt.pm = (pt.pm + w * d_pm).clamp(0.0, 100.0);
            let new_se = (old_se * old_se + w * w * d_var).max(0.25 * 0.25).sqrt();
            let se_ratio = new_se / old_se;
            pt.se = new_se;
            pt.ci90 = [
                (pt.pm + (pt.ci90[0] - old_pm) * se_ratio).clamp(0.0, 100.0),
                (pt.pm + (pt.ci90[1] - old_pm) * se_ratio).clamp(0.0, 100.0),
            ];
            pt.turns = (pt.turns + w * d_turns).max(1.0);
            pt.p95 = (pt.p95 + w * d_p95).max(pt.turns);
            pt.sd_pct = (pt.sd_pct + w * d_sd).clamp(0.0, 100.0);
            pt.skill = (pt.skill + w * d_sk).clamp(0.0, 100.0);
            pt.pacing = (pt.pacing + w * d_pc).clamp(0.0, 100.0);
            pt.arc = (pt.arc + w * d_ar).clamp(0.0, 100.0);
            pt.fairness = (pt.fairness + w * d_fr).clamp(0.0, 100.0);
            pt.loss_pct = (pt.loss_pct + w * d_loss).clamp(0.0, 100.0);
            pt.p_ok = (pt.p_ok + w * d_pok).clamp(0.0, 1.0);
            let bgg_local = (exact_base_bgg + 5.0 * (pt.bgg_delta - opt_bgg_delta)).clamp(3.0, 9.5);
            let bgg_norm = ((bgg_local - 3.0) * 20.0).clamp(0.0, 100.0);
            pt.joint_p = 0.55 * pt.pm + 0.45 * bgg_norm;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconcile_target_curve_propagates_cokriging_smoothly_without_crater_at_opt() {
        let mut curve: Vec<TargetCurvePoint> = (24i16..=34i16)
            .map(|t| {
                let d = f64::from(t - 29);
                let pm = 86.4 - 0.08 * d * d;
                let se = 2.5;
                let bgg_delta = -0.01 * d;
                let bgg_norm = ((7.65 + bgg_delta - 3.0) * 20.0).clamp(0.0, 100.0);
                TargetCurvePoint {
                    target: t,
                    n: if t == 29 { 12 } else { 0 },
                    sym_n: if t == 29 { 12 } else { 0 },
                    ec_n: 0,
                    pm,
                    se,
                    ci90: [pm - 1.64 * se, pm + 1.64 * se],
                    turns: 38.0 + 1.2 * d,
                    p95: 55.0 + 1.4 * d,
                    sd_pct: 1.0,
                    skill: 85.0,
                    pacing: 92.0,
                    arc: 84.0,
                    fairness: 83.0,
                    loss_pct: 9.0,
                    p_ok: 1.0,
                    bgg_delta,
                    joint_p: 0.55 * pm + 0.45 * bgg_norm,
                }
            })
            .collect();

        let mut post_mean = [0.0f64; NUM_METRICS];
        post_mean[4] = 39.5;
        post_mean[5] = 56.5;
        post_mean[7] = 0.012;
        post_mean[12] = 0.095;
        let pc = PosteriorCell {
            n: 12,
            ec_n: 0,
            curve_sym_n: 12,
            curve_ec_n: 0,
            curve_max_p_ok: 1.0,
            post_mean,
            prior_pm: 86.4,
            point_ai: AiCellScore {
                pm: 82.66,
                sk: 81.0,
                pc: 91.0,
                ar: 81.5,
                fr: 80.5,
                ok: true,
            },
            pm_draws: Vec::new(),
            bgg_delta_draws: Vec::new(),
            ok_draws: Vec::new(),
            pm_mean: 82.66,
            se_pm: 3.1,
            ci90_pm: [77.5, 87.8],
            p_ok: 1.0,
        };

        reconcile_target_curve_with_opt(&mut curve, 29, &pc, 7.60);

        let pt28 = &curve[4];
        let pt29 = &curve[5];
        let pt30 = &curve[6];
        assert!((pt29.pm - 82.66).abs() < 1e-9);
        assert!((pt29.joint_p - (0.55 * 82.66 + 0.45 * 92.0)).abs() < 1e-9);
        // Must remain smooth at opt_t (no 1-point crater relative to immediate neighbors!)
        let mid_pm = f64::midpoint(pt28.pm, pt30.pm);
        let mid_j = f64::midpoint(pt28.joint_p, pt30.joint_p);
        assert!(
            (pt29.pm - mid_pm).abs() < 0.15,
            "unexpected discontinuity in pm at opt_t: {} vs neighbors {} / {}",
            pt29.pm,
            pt28.pm,
            pt30.pm
        );
        assert!(
            (pt29.joint_p - mid_j).abs() < 0.15,
            "unexpected discontinuity in joint_p at opt_t: {} vs neighbors {} / {}",
            pt29.joint_p,
            pt28.joint_p,
            pt30.joint_p
        );
    }

    #[test]
    fn build_batch_from_plan_respects_block_alignment_non_overlap_and_scout_gate() {
        use crate::bayes_surrogate::{
            SweepAxesConfig, SweepConfig, SweepConstraints, SweepSamplerConfig, TargetRangeConfig,
        };
        use crate::bayes_worker::CellUncertaintySummary;
        use crate::v7_lab::{RawCellAccumulator, build_v7_lab_row};

        let sweep_cfg = SweepConfig {
            schema_version: 1,
            updated_at: "2026-12-23T00:00:00Z".to_owned(),
            updated_by: None,
            axes: SweepAxesConfig {
                board: vec!["open".to_owned()],
                turn_order: vec!["choice".to_owned(), "play-then-move".to_owned()],
                hazards: vec!["physical-only".to_owned()],
                void_rule: vec!["optional-swap".to_owned()],
                hazard_move: vec!["ricochet".to_owned()],
                luck: vec!["draw2-keep3".to_owned()],
                sanctuary_slot: vec!["none".to_owned()],
                sanctuary_mode: Vec::new(),
                know_how_override: vec!["remove-only".to_owned()],
                command: vec!["canon5".to_owned()],
                deck_exhaustion: vec!["reshuffle".to_owned()],
                target_ladders: Vec::new(),
                move_steps: vec!["5".to_owned()],
                power_use: vec!["mandatory".to_owned()],
                fresh_hex: vec!["off".to_owned()],
                goal_swap: vec!["blind-top".to_owned()],
            },
            target_ladders: Vec::new(),
            target_range: TargetRangeConfig {
                min: 12,
                max: 28,
                coarse_step: 4,
            },
            constraints: SweepConstraints {
                require_coherent: true,
            },
            sampler: SweepSamplerConfig {
                max_cell_n: 60,
                frontier_alpha: 0.5,
                open_weight: 0.5,
                batch_games: 60,
            },
        };
        let space = CartesianSpace::from_sweep_config(sweep_cfg.clone()).expect("space");
        let fp = space.feature_plan.clone();
        let dim = fp.dim;
        let mut d_opt_cov = vec![0.0f64; dim * dim];
        for i in 0..dim {
            d_opt_cov[i * dim + i] = 0.25;
        }

        let cfgs = space.enumerate_all();
        assert_eq!(cfgs.len(), 2);
        let cfg0 = Arc::new(cfgs[0].clone());
        let cfg1 = Arc::new(cfgs[1].clone());
        let ax0 = cfg0.axes.clone();
        let ax1 = cfg1.axes.clone();

        let sk_scouted = semantic_cell_key(&ax0, 4, 18);
        let sk_inflight = semantic_cell_key(&ax1, 4, 18);

        let dummy_acc = RawCellAccumulator::new("cfg0".to_owned(), 4, 18);
        let dummy_row = build_v7_lab_row(
            10,
            "cfg0",
            "cfg0",
            &ax0,
            4,
            18,
            0,
            dummy_acc.sym.finalize(),
            None,
            None,
            None,
        );
        let dummy_unc = CellUncertaintySummary {
            key: sk_scouted.clone(),
            players: 4,
            target: 18,
            games_per_match: 0,
            sym_games: 3,
            ec_games: 0,
            cp_games: 0,
            pol0_games: 0,
            ec_block_count: 0,
            ec_gap_se: None,
            cp_block_count: 0,
            cp_gap_se: None,
            ec_margin_mean: None,
            ec_margin_se: None,
            ec_gap_margin_corr: None,
            cp_margin_mean: None,
            cp_margin_se: None,
            cp_gap_margin_corr: None,
            pol0_means: None,
            sym_by_deal: Vec::new(),
            pol0_by_deal: Vec::new(),
            turns_se: Some(2.0),
            late_lc_se: None,
            close_2nd_se: None,
            ru_margin_se: None,
            kl_se: None,
            q_spread_se: None,
            dead_ends_se: None,
            voids_se: None,
            sd_count: 0,
            draw_count: 0,
            sd_or_draw_count: Some(0),
            vvl_tot: 0,
            ded_tot: 0,
            mv_tot: 100,
            unclamp_tot: 10,
            scoring_turn_tot: 50,
            pturn_tot: 100,
            max_fizzle_num: 0,
            max_fizzle_den: 0,
        };
        let mut measured = BTreeMap::new();
        measured.insert(
            sk_scouted.clone(),
            CellOutput {
                cell_key: sk_scouted.clone(),
                row: dummy_row,
                uncertainty: dummy_unc,
            },
        );

        let c0 = WeightedCellCandidate {
            cfg: Arc::clone(&cfg0),
            p: 4,
            target: 18,
            p_ok: 0.9,
            w_front: 10.0,
            w_equal: 5.0,
        };
        let c1 = WeightedCellCandidate {
            cfg: Arc::clone(&cfg1),
            p: 4,
            target: 18,
            p_ok: 0.9,
            w_front: 10.0,
            w_equal: 5.0,
        };
        let mut frontier_by_board = HashMap::new();
        frontier_by_board.insert(BoardId::Open, vec![c0.clone(), c1.clone()]);
        let mut measured_equal_by_board = HashMap::new();
        measured_equal_by_board.insert(BoardId::Open, vec![c0.clone()]);
        let mut all_exact_by_board = HashMap::new();
        all_exact_by_board.insert(BoardId::Open, vec![c0, c1]);

        let plan = SnapshotPlan {
            is_lazy_mode: false,
            feature_plan: fp,
            frontier_by_board,
            measured_equal_by_board,
            all_exact_by_board,
            unmeas_board_count: HashMap::from([(BoardId::Open, 1)]),
            u_eff_by_board: HashMap::from([(BoardId::Open, 1)]),
            avg_unmeas_equal_w: HashMap::from([(BoardId::Open, 1.0)]),
            measured_keys_by_board: HashMap::from([(BoardId::Open, HashSet::new())]),
            d_opt_cov,
            d_opt_dim: dim,
            turns_beta_by_p: std::array::from_fn(|_| Vec::new()),
            turns_n_obs: 0,
            has_any_eligible: true,
        };

        let board_weights = HashMap::from([(BoardId::Open, 1.0)]);
        let in_flight = HashSet::from([sk_inflight.clone()]);
        let pending_scout_refresh = HashSet::from([sk_scouted.clone()]);
        let newly_measured_rule_keys = HashSet::new();

        let batch = build_batch_from_plan(
            1,
            &plan,
            &sweep_cfg,
            &space,
            &board_weights,
            &measured,
            &in_flight,
            &pending_scout_refresh,
            &newly_measured_rule_keys,
            &[],
        );

        let mut seen = HashSet::new();
        for t in &batch.tasks {
            let sk = semantic_cell_key(&t.axes, t.players, t.target);
            assert!(seen.insert(sk.clone()), "duplicate cell_key in batch: {sk}");
            assert!(!in_flight.contains(&sk), "batch overlapped in_flight cell {sk}");
            assert_ne!(
                sk, sk_scouted,
                "pending_scout_refresh cell must NOT be promoted to Ec/Cp before surrogate scoring"
            );
            let bsz = block_size_for_players(t.players);
            if let Some(ec) = t.target_n_ec
                && ec > 0
            {
                assert_eq!(ec % bsz, 0, "target_n_ec={ec} not aligned to block_size={bsz}");
            }
            if let Some(cp) = t.target_n_cp
                && cp > 0
            {
                assert_eq!(cp % bsz, 0, "target_n_cp={cp} not aligned to block_size={bsz}");
            }
        }
    }

    #[test]
    fn stage3_mc_seed_is_deterministic_by_config_key() {
        let k1 = "open|choice|physical-only|optional-swap|ricochet|draw2-keep3|none|none|remove-only|canon5|reshuffle|5|mandatory|off|blind-top";
        let k2 = "pm9|choice|physical-only|optional-swap|ricochet|draw2-keep3|none|none|remove-only|canon5|reshuffle|5|mandatory|off|blind-top";
        assert_eq!(stage3_mc_seed(k1), stage3_mc_seed(k1));
        assert_ne!(stage3_mc_seed(k1), stage3_mc_seed(k2));
    }

    #[test]
    fn loop5_model_name_and_adaptive_cadence_behave_as_expected() {
        assert_eq!(
            format_loop5_model_name("alphazero-generalist-v11.laz"),
            "v11 AlphaZero"
        );
        assert_eq!(
            format_loop5_model_name("alphazero-generalist-v12.laz"),
            "v12 AlphaZero"
        );
        assert_eq!(
            format_loop5_model_name("custom-net.laz"),
            "custom-net AlphaZero"
        );
        assert_eq!(adaptive_publish_cadence(500), 1);
        assert_eq!(adaptive_publish_cadence(5_000), 3);
        assert_eq!(adaptive_publish_cadence(20_000), 6);
        assert_eq!(adaptive_publish_cadence(50_000), 8);
        assert_eq!(adaptive_publish_cadence(85_000), 10);
        assert_eq!(adaptive_publish_cadence(180_000), 12);
    }

    #[test]
    fn pruned_scout_detects_off_peak_sym_scouts_without_false_positives() {
        let mk_cell = |ec_n, curve_sym_n, curve_ec_n, p_ok, curve_max_p_ok| PosteriorCell {
            n: ec_n,
            ec_n,
            curve_sym_n,
            curve_ec_n,
            curve_max_p_ok,
            post_mean: [0.0; NUM_METRICS],
            prior_pm: 70.0,
            point_ai: AiCellScore {
                pm: 70.0,
                sk: 70.0,
                pc: 70.0,
                ar: 70.0,
                fr: 70.0,
                ok: p_ok >= 0.5,
            },
            pm_draws: Vec::new(),
            bgg_delta_draws: Vec::new(),
            ok_draws: Vec::new(),
            pm_mean: 70.0,
            se_pm: 2.0,
            ci90_pm: [66.0, 74.0],
            p_ok,
        };

        // Case 1: Phase-1 Sym scout ran at cand_t != opt_t (`curve_sym_n == 3`),
        // zero full-skill games, and every target fails the 0.10 gate -> MUST prune cell & rule!
        let off_peak_dead = mk_cell(0, 3, 0, 0.02, 0.04);
        assert!(is_pruned_scout_cell(&off_peak_dead));
        let unmeas = mk_cell(0, 0, 0, 0.50, 0.50);
        let dead_rule = [
            unmeas.clone(),
            unmeas.clone(),
            off_peak_dead.clone(),
            unmeas.clone(),
            unmeas.clone(),
        ];
        assert!(is_pruned_scout_rule(&dead_rule, 0.02));
        // If joint p_gate_pass >= 0.10, rule is NOT pruned even if one cell failed.
        assert!(!is_pruned_scout_rule(&dead_rule, 0.25));

        // Case 2: Off-peak full-skill games (`curve_ec_n > 0`) must NEVER be treated as a pruned scout.
        let off_peak_skill = mk_cell(0, 12, 12, 0.02, 0.04);
        assert!(!is_pruned_scout_cell(&off_peak_skill));

        // Case 3: Another target on the curve passes >= 0.10 (`curve_max_p_ok >= 0.10`) -> NOT pruned!
        let salvageable = mk_cell(0, 3, 0, 0.05, 0.25);
        assert!(!is_pruned_scout_cell(&salvageable));
    }

    #[test]
    fn lazy_target_opt_matches_materialized_curves_bit_for_bit() {
        use crate::bayes_surrogate::{
            SweepAxesConfig, SweepConfig, SweepConstraints, SweepSamplerConfig, TargetRangeConfig,
        };
        let sweep_cfg = SweepConfig {
            schema_version: 1,
            updated_at: "2026-12-24T00:00:00Z".to_owned(),
            updated_by: None,
            axes: SweepAxesConfig {
                board: vec!["open".to_owned()],
                turn_order: vec!["choice".to_owned()],
                hazards: vec!["physical-only".to_owned()],
                void_rule: vec!["optional-swap".to_owned()],
                hazard_move: vec!["ricochet".to_owned()],
                luck: vec!["draw2-keep3".to_owned()],
                sanctuary_slot: vec!["none".to_owned()],
                sanctuary_mode: Vec::new(),
                know_how_override: vec!["remove-only".to_owned()],
                command: vec!["canon5".to_owned()],
                deck_exhaustion: vec!["reshuffle".to_owned()],
                target_ladders: Vec::new(),
                move_steps: vec!["5".to_owned()],
                power_use: vec!["mandatory".to_owned()],
                fresh_hex: vec!["off".to_owned()],
                goal_swap: vec!["blind-top".to_owned()],
            },
            target_ladders: Vec::new(),
            target_range: TargetRangeConfig {
                min: 10,
                max: 40,
                coarse_step: 1,
            },
            constraints: SweepConstraints {
                require_coherent: true,
            },
            sampler: SweepSamplerConfig {
                max_cell_n: 180,
                frontier_alpha: 0.75,
                open_weight: 0.8,
                batch_games: 1000,
            },
        };

        let space = CartesianSpace::from_sweep_config(sweep_cfg).expect("space");
        let cfg = space.enumerate_all().into_iter().next().expect("cfg");
        let fp = &space.feature_plan;
        let measured: BTreeMap<String, CellOutput> = BTreeMap::new();
        let SurrogateStageOutput {
            crn_cv,
            hier_results,
            ec_margin_aux,
            ec_margin_rho,
            cp_margin_aux,
            cp_margin_rho,
        } = fit_surrogate_stage(&measured, fp);
        let t_min = space.target_range.min;
        let t_max = space.target_range.max;
        let target_basis = TargetCurveBasis::new(fp, t_min, t_max);
        let bgg_grad_by_p: HashMap<usize, BggGradVec> =
            PLAYERS.into_iter().map(|p| (p, BggGradVec::default())).collect();
        let measured_targets_by_rule: HashMap<String, Vec<(usize, i16)>> = HashMap::new();
        let ctx = Stage25Context {
            fp,
            hier_results: &hier_results,
            crn_cv: &crn_cv,
            ec_margin_aux: &ec_margin_aux,
            ec_margin_rho,
            cp_margin_aux: &cp_margin_aux,
            cp_margin_rho,
            target_basis: &target_basis,
            bgg_grad_by_p: &bgg_grad_by_p,
            measured: &measured,
            measured_targets_by_rule: &measured_targets_by_rule,
            t_min,
            t_max,
        };

        let mut sc_lazy = Stage25Scratch::new(target_basis.n_t);
        let mut sc_full = Stage25Scratch::new(target_basis.n_t);
        let (opt_lazy, curves_lazy) = evaluate_config_target_opt(&ctx, &mut sc_lazy, &cfg, false);
        let (opt_full, curves_full) = evaluate_config_target_opt(&ctx, &mut sc_full, &cfg, true);

        assert!(curves_lazy.is_none());
        let curves = curves_full.expect("full curves");
        assert_eq!(curves[0].len(), target_basis.n_t);
        assert_eq!(opt_lazy.optimal, opt_full.optimal);
        assert_eq!(opt_lazy.monotonic, opt_full.monotonic);
        assert_eq!(opt_lazy.at_bounds, opt_full.at_bounds);
        assert_eq!(opt_lazy.curve_sym_n, opt_full.curve_sym_n);
        assert_eq!(opt_lazy.curve_ec_n, opt_full.curve_ec_n);
        assert_eq!(opt_lazy.curve_max_p_ok, opt_full.curve_max_p_ok);
        assert_eq!(opt_lazy.gp_pseudo_obs, opt_full.gp_pseudo_obs);
    }

    #[test]
    fn shutdown_signal_listener_registers_synchronously_off_tokio_thread() {
        let stop_flag = Arc::new(AtomicBool::new(false));
        spawn_shutdown_signal_listener(Arc::clone(&stop_flag))
            .expect("signal listener thread registers handlers immediately");
        assert!(!stop_flag.load(Ordering::SeqCst));
    }
}
