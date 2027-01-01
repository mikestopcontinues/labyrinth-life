//! Multi benchmark datasets, canonical read-transaction SQLite feature loader with reduced-vector
//! deduplication, player-count cost model matching `bayes_explorer`, nested block environment
//! generator, and exact incremental-precision hierarchical Multi [`PosteriorAdapter`].

use crate::metrics::{fnv1a_step, keyed_normal};
use anyhow::{Result, ensure};
use lablife_lab::surrogate::{
    AcqDiagnostics, AcqDistribution, AcqSelector, JointActionDraw, Mulberry32, PRIMARY_PLAYERS,
    PosteriorAdapter, RidgeFit, SparseRow, StreamRng, cholesky_lower_with_diagnostics,
    sherman_morrison_update,
};
use lablife_store::mp::SweepSqliteReader;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

pub const MP_REF_AI: f64 = 72.0;
pub const MP_REF_BGG: f64 = 7.45;
pub const MP_SCALES: [f64; 2] = [8.0, 0.20];
pub const DEPTH_LADDER: [usize; 5] = [3, 12, 24, 48, 96];
pub const BASE_NOISE_AI: f64 = 16.0;
pub const BASE_NOISE_BGG: f64 = 0.22;
pub const BASE_NOISE_GATE: f64 = 1.10;
/// Exact production player-count cost divisor (`crates/lablife-train/src/bayes_explorer/types.rs:17`).
pub const PRODUCTION_COST_FACTOR: [f64; 7] = [1.0, 1.0, 1.45, 1.0, 1.0, 1.05, 1.15];

/// Canonical feature-vector signature for strict reduced-space deduplication (L4).
#[must_use]
pub fn feature_signature(row: &SparseRow) -> Vec<(u16, u64)> {
    let mut pairs: Vec<(u16, u64)> = row
        .idx
        .iter()
        .zip(&row.val)
        .map(|(&c, &v)| (c, (v + 0.0).to_bits()))
        .collect();
    pairs.sort_unstable();
    pairs
}

/// Exact incremental precision gain `w(n1) - w(n0)` when advancing an arm from `n0` to `n1`
/// observations under hierarchical random-effect variance `tau2` and per-game noise `sigma2`.
#[must_use]
pub fn incremental_precision(n0: usize, n1: usize, tau2: f64, sigma2: f64) -> f64 {
    if n1 <= n0 {
        return 0.0;
    }
    let w0 = if n0 == 0 {
        0.0
    } else {
        1.0 / (tau2 + sigma2 / (n0 as f64)).max(1e-12)
    };
    let w1 = 1.0 / (tau2 + sigma2 / (n1 as f64)).max(1e-12);
    (w1 - w0).max(0.0)
}

#[derive(Debug, Clone, Copy)]
pub struct UnifiedMultiSpec {
    pub dist: AcqDistribution,
    pub kappa: f64,
    pub selector: AcqSelector,
    pub include_res: bool,
    pub enable_kb: bool,
    /// Fraction of `batch_cost_budget` reserved for exact-Δw D-optimal coverage fill.
    pub dopt_floor_share: f64,
}

#[derive(Debug, Clone, Copy)]
pub enum MultiPolicy {
    ProdFaithfulExact,
    SimplifiedProxyV3,
    UniformRandom,
    PureDOpt,
    GaussTsKb075Ep,
    GaussTsKb100Res,
    StudentT5TsKb075Ep,
    GaussTttsKb075Ep,
    GaussTttsKb100Res,
    StudentT5TttsKb075Ep,
    StudentT5TttsKb100Res,
    // KB-off ablations isolating sequential Kriging Believer on Multi.
    GaussTsNoKb075Ep,
    GaussTttsNoKb100Res,
    StudentT5TttsNoKb100Res,
    // Coverage/D-opt hybrid floor arms testing HV vs holdout RMSE trade-off.
    GaussTttsKb100ResDopt20,
    GaussTttsKb100ResDopt35,
    StudentT5TttsKb100ResDopt20,
    StudentT5TttsKb100ResDopt35,
}

impl MultiPolicy {
    pub const ALL: [Self; 18] = [
        Self::ProdFaithfulExact,
        Self::SimplifiedProxyV3,
        Self::UniformRandom,
        Self::PureDOpt,
        Self::GaussTsKb075Ep,
        Self::GaussTsKb100Res,
        Self::StudentT5TsKb075Ep,
        Self::GaussTttsKb075Ep,
        Self::GaussTttsKb100Res,
        Self::StudentT5TttsKb075Ep,
        Self::StudentT5TttsKb100Res,
        Self::GaussTsNoKb075Ep,
        Self::GaussTttsNoKb100Res,
        Self::StudentT5TttsNoKb100Res,
        Self::GaussTttsKb100ResDopt20,
        Self::GaussTttsKb100ResDopt35,
        Self::StudentT5TttsKb100ResDopt20,
        Self::StudentT5TttsKb100ResDopt35,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::ProdFaithfulExact => "Prod-Faithful Multi (exact, α=0.75)",
            Self::SimplifiedProxyV3 => "Simplified Multi Proxy (v3 ref)",
            Self::UniformRandom => "Uniform Eligible Random",
            Self::PureDOpt => "Pure Cost-Aware D-Optimal (exact Δw)",
            Self::GaussTsKb075Ep => "Gaussian TS+KB (κ=0.75, ep)",
            Self::GaussTsKb100Res => "Gaussian TS+KB (κ=1.00, +res)",
            Self::StudentT5TsKb075Ep => "Student-t5 TS+KB (κ=0.75, ep)",
            Self::GaussTttsKb075Ep => "Gaussian TTTS+KB (κ=0.75, ep)",
            Self::GaussTttsKb100Res => "Gaussian TTTS+KB (κ=1.00, +res)",
            Self::StudentT5TttsKb075Ep => "Student-t5 TTTS+KB (κ=0.75, ep)",
            Self::StudentT5TttsKb100Res => "Student-t5 TTTS+KB (κ=1.00, +res)",
            Self::GaussTsNoKb075Ep => "Gaussian TS, KB-off (κ=0.75, ep)",
            Self::GaussTttsNoKb100Res => "Gaussian TTTS, KB-off (κ=1.00, +res)",
            Self::StudentT5TttsNoKb100Res => "Student-t5 TTTS, KB-off (κ=1.00, +res)",
            Self::GaussTttsKb100ResDopt20 => "Gaussian TTTS+KB (1.00,+res) +20% D-opt",
            Self::GaussTttsKb100ResDopt35 => "Gaussian TTTS+KB (1.00,+res) +35% D-opt",
            Self::StudentT5TttsKb100ResDopt20 => "Student-t5 TTTS+KB (1.00,+res) +20% D-opt",
            Self::StudentT5TttsKb100ResDopt35 => "Student-t5 TTTS+KB (1.00,+res) +35% D-opt",
        }
    }

    pub fn unified_spec(self) -> Option<UnifiedMultiSpec> {
        let g = AcqDistribution::Gaussian;
        let t5 = AcqDistribution::StudentT { df_nu: 5.0 };
        let ts = AcqSelector::Thompson;
        let ttts = AcqSelector::TruncatedTopTwo {
            beta: 0.5,
            max_retries: 8,
        };
        let mk =
            |dist, kappa, selector, include_res, enable_kb, dopt_floor_share| UnifiedMultiSpec {
                dist,
                kappa,
                selector,
                include_res,
                enable_kb,
                dopt_floor_share,
            };
        match self {
            Self::GaussTsKb075Ep => Some(mk(g, 0.75, ts, false, true, 0.0)),
            Self::GaussTsKb100Res => Some(mk(g, 1.00, ts, true, true, 0.0)),
            Self::StudentT5TsKb075Ep => Some(mk(t5, 0.75, ts, false, true, 0.0)),
            Self::GaussTttsKb075Ep => Some(mk(g, 0.75, ttts, false, true, 0.0)),
            Self::GaussTttsKb100Res => Some(mk(g, 1.00, ttts, true, true, 0.0)),
            Self::StudentT5TttsKb075Ep => Some(mk(t5, 0.75, ttts, false, true, 0.0)),
            Self::StudentT5TttsKb100Res => Some(mk(t5, 1.00, ttts, true, true, 0.0)),
            Self::GaussTsNoKb075Ep => Some(mk(g, 0.75, ts, false, false, 0.0)),
            Self::GaussTttsNoKb100Res => Some(mk(g, 1.00, ttts, true, false, 0.0)),
            Self::StudentT5TttsNoKb100Res => Some(mk(t5, 1.00, ttts, true, false, 0.0)),
            Self::GaussTttsKb100ResDopt20 => Some(mk(g, 1.00, ttts, true, true, 0.20)),
            Self::GaussTttsKb100ResDopt35 => Some(mk(g, 1.00, ttts, true, true, 0.35)),
            Self::StudentT5TttsKb100ResDopt20 => Some(mk(t5, 1.00, ttts, true, true, 0.20)),
            Self::StudentT5TttsKb100ResDopt35 => Some(mk(t5, 1.00, ttts, true, true, 0.35)),
            Self::ProdFaithfulExact
            | Self::SimplifiedProxyV3
            | Self::UniformRandom
            | Self::PureDOpt => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MultiArmSpec {
    pub board_group: usize,
    pub players: usize,
    pub row: SparseRow,
    pub cost_mult: f64,
    pub true_ai: f64,
    pub true_bgg: f64,
    pub true_gate: f64,
    pub block_ai: [f64; 5],
    pub block_bgg: [f64; 5],
    pub block_gate: [f64; 5],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ArmState {
    pub depth_stage: usize,
    pub n_games: usize,
    pub mean_ai: f64,
    pub mean_bgg: f64,
    pub mean_gate: f64,
}

impl ArmState {
    #[must_use]
    pub fn next_delta_games(self) -> Option<usize> {
        if self.depth_stage >= DEPTH_LADDER.len() {
            return None;
        }
        Some(DEPTH_LADDER[self.depth_stage].saturating_sub(self.n_games))
    }

    pub fn observe_next(&mut self, arm: &MultiArmSpec) -> f64 {
        let Some(dn) = self.next_delta_games() else {
            return 0.0;
        };
        let stage = self.depth_stage;
        let old_n = self.n_games as f64;
        let add_n = dn as f64;
        let new_n = old_n + add_n;
        self.mean_ai = (old_n * self.mean_ai + add_n * arm.block_ai[stage]) / new_n;
        self.mean_bgg = (old_n * self.mean_bgg + add_n * arm.block_bgg[stage]) / new_n;
        self.mean_gate = (old_n * self.mean_gate + add_n * arm.block_gate[stage]) / new_n;
        self.n_games += dn;
        self.depth_stage += 1;
        add_n * arm.cost_mult
    }
}

pub struct MultiShadowAdapter<'a> {
    arms: &'a [MultiArmSpec],
    states: &'a [ArmState],
    fantasy_extra_n: Vec<usize>,
    include_arm_residual: bool,
    dim: usize,
    ai_beta: Vec<f64>,
    pub ai_cov: Vec<f64>,
    ai_chol: Vec<f64>,
    ai_tau2: f64,
    bgg_beta: Vec<f64>,
    bgg_cov: Vec<f64>,
    bgg_chol: Vec<f64>,
    bgg_tau2: f64,
    gate_beta: Vec<f64>,
    gate_cov: Vec<f64>,
    gate_chol: Vec<f64>,
    gate_tau2: f64,
    rho_ai_bgg: f64,
    rho_ai_gate: f64,
}

impl<'a> MultiShadowAdapter<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn try_new(
        arms: &'a [MultiArmSpec],
        states: &'a [ArmState],
        ai_fit: &RidgeFit,
        bgg_fit: &RidgeFit,
        gate_fit: &RidgeFit,
        rho_ai_bgg: f64,
        rho_ai_gate: f64,
        include_arm_residual: bool,
        diag: &mut AcqDiagnostics,
    ) -> Result<Self> {
        let dim = ai_fit.dim;
        let ai_chol = cholesky_lower_with_diagnostics(&ai_fit.cov_beta, dim, diag)?;
        let bgg_chol = cholesky_lower_with_diagnostics(&bgg_fit.cov_beta, dim, diag)?;
        let gate_chol = cholesky_lower_with_diagnostics(&gate_fit.cov_beta, dim, diag)?;
        Ok(Self {
            arms,
            states,
            fantasy_extra_n: vec![0; arms.len()],
            include_arm_residual,
            dim,
            ai_beta: ai_fit.beta.clone(),
            ai_cov: ai_fit.cov_beta.clone(),
            ai_chol,
            ai_tau2: ai_fit.tau2,
            bgg_beta: bgg_fit.beta.clone(),
            bgg_cov: bgg_fit.cov_beta.clone(),
            bgg_chol,
            bgg_tau2: bgg_fit.tau2,
            gate_beta: gate_fit.beta.clone(),
            gate_cov: gate_fit.cov_beta.clone(),
            gate_chol,
            gate_tau2: gate_fit.tau2,
            rho_ai_bgg: rho_ai_bgg.clamp(-0.9, 0.9),
            rho_ai_gate: rho_ai_gate.clamp(-0.9, 0.9),
        })
    }
}

impl PosteriorAdapter for MultiShadowAdapter<'_> {
    fn candidate_count(&self) -> usize {
        self.arms.len()
    }

    fn num_objectives(&self) -> usize {
        2
    }

    fn objective_scales(&self) -> [f64; 2] {
        MP_SCALES
    }

    fn draw_joint_landscape(
        &self,
        scale_mult: f64,
        rng: &mut StreamRng,
        _diag: &mut AcqDiagnostics,
        out: &mut [JointActionDraw],
    ) {
        let mut z_ai = vec![0.0; self.dim];
        let mut z_bgg = vec![0.0; self.dim];
        let mut z_gate = vec![0.0; self.dim];
        let s_bgg = (1.0 - self.rho_ai_bgg * self.rho_ai_bgg).max(0.0).sqrt();
        let s_gate = (1.0 - self.rho_ai_gate * self.rho_ai_gate).max(0.0).sqrt();
        for j in 0..self.dim {
            let za = rng.next_normal();
            z_ai[j] = za;
            z_bgg[j] = self.rho_ai_bgg * za + s_bgg * rng.next_normal();
            z_gate[j] = self.rho_ai_gate * za + s_gate * rng.next_normal();
        }
        let mut b_ai = vec![0.0; self.dim];
        let mut b_bgg = vec![0.0; self.dim];
        let mut b_gate = vec![0.0; self.dim];
        let apply_chol = |beta: &[f64], l: &[f64], z: &[f64], dst: &mut [f64]| {
            for i in 0..self.dim {
                let row = i * self.dim;
                let mut acc = 0.0;
                for j in 0..=i {
                    acc += l[row + j] * z[j];
                }
                dst[i] = beta[i] + scale_mult * acc;
            }
        };
        apply_chol(&self.ai_beta, &self.ai_chol, &z_ai, &mut b_ai);
        apply_chol(&self.bgg_beta, &self.bgg_chol, &z_bgg, &mut b_bgg);
        apply_chol(&self.gate_beta, &self.gate_chol, &z_gate, &mut b_gate);

        for (arm_i, ((slot, arm), st)) in out.iter_mut().zip(self.arms).zip(self.states).enumerate()
        {
            let mut ra = 0.0;
            let mut rb = 0.0;
            let mut rg = 0.0;
            for (&c, &w) in arm.row.idx.iter().zip(&arm.row.val) {
                let idx = usize::from(c);
                ra += w * b_ai[idx];
                rb += w * b_bgg[idx];
                rg += w * b_gate[idx];
            }
            let eff_n = st.n_games + self.fantasy_extra_n[arm_i];
            let (ka, kb, kg) = if eff_n > 0 {
                let nf = eff_n as f64;
                (
                    self.ai_tau2 / (self.ai_tau2 + (BASE_NOISE_AI * BASE_NOISE_AI) / nf),
                    self.bgg_tau2 / (self.bgg_tau2 + (BASE_NOISE_BGG * BASE_NOISE_BGG) / nf),
                    self.gate_tau2 / (self.gate_tau2 + (BASE_NOISE_GATE * BASE_NOISE_GATE) / nf),
                )
            } else {
                (0.0, 0.0, 0.0)
            };
            let (mean_a, mean_b, mean_g) = if st.n_games > 0 {
                let nf = st.n_games as f64;
                let k_obs_a = self.ai_tau2 / (self.ai_tau2 + (BASE_NOISE_AI * BASE_NOISE_AI) / nf);
                let k_obs_b =
                    self.bgg_tau2 / (self.bgg_tau2 + (BASE_NOISE_BGG * BASE_NOISE_BGG) / nf);
                let k_obs_g =
                    self.gate_tau2 / (self.gate_tau2 + (BASE_NOISE_GATE * BASE_NOISE_GATE) / nf);
                (
                    (1.0 - k_obs_a) * ra + k_obs_a * st.mean_ai,
                    (1.0 - k_obs_b) * rb + k_obs_b * st.mean_bgg,
                    (1.0 - k_obs_g) * rg + k_obs_g * st.mean_gate,
                )
            } else {
                (ra, rb, rg)
            };
            let (ai_v, bgg_v, gate_v) = if self.include_arm_residual {
                let ea = rng.next_normal();
                let eb = self.rho_ai_bgg * ea + s_bgg * rng.next_normal();
                let eg = self.rho_ai_gate * ea + s_gate * rng.next_normal();
                (
                    mean_a + scale_mult * ((1.0 - ka) * self.ai_tau2).max(0.0).sqrt() * ea,
                    mean_b + scale_mult * ((1.0 - kb) * self.bgg_tau2).max(0.0).sqrt() * eb,
                    mean_g + scale_mult * ((1.0 - kg) * self.gate_tau2).max(0.0).sqrt() * eg,
                )
            } else {
                (mean_a, mean_b, mean_g)
            };
            *slot = JointActionDraw {
                obj0: ai_v,
                obj1: bgg_v,
                feasible: gate_v >= 0.0,
                feasibility_prob: 1.0 / (1.0 + (-gate_v * 2.0).exp()),
            };
        }
    }

    fn apply_fantasy_update(&mut self, action_idx: usize, diag: &mut AcqDiagnostics) {
        let Some(arm) = self.arms.get(action_idx) else {
            return;
        };
        let Some(dn) = self.states[action_idx].next_delta_games() else {
            return;
        };
        let n0 = self.states[action_idx].n_games + self.fantasy_extra_n[action_idx];
        let n1 = n0 + dn;
        self.fantasy_extra_n[action_idx] += dn;

        let dw_a = incremental_precision(n0, n1, self.ai_tau2, BASE_NOISE_AI * BASE_NOISE_AI);
        let dw_b = incremental_precision(n0, n1, self.bgg_tau2, BASE_NOISE_BGG * BASE_NOISE_BGG);
        let dw_g = incremental_precision(n0, n1, self.gate_tau2, BASE_NOISE_GATE * BASE_NOISE_GATE);
        if dw_a > 1e-12 {
            sherman_morrison_update(&mut self.ai_cov, &arm.row, self.dim, 1.0 / dw_a);
            if let Ok(c) = cholesky_lower_with_diagnostics(&self.ai_cov, self.dim, diag) {
                self.ai_chol = c;
            }
        }
        if dw_b > 1e-12 {
            sherman_morrison_update(&mut self.bgg_cov, &arm.row, self.dim, 1.0 / dw_b);
            if let Ok(c) = cholesky_lower_with_diagnostics(&self.bgg_cov, self.dim, diag) {
                self.bgg_chol = c;
            }
        }
        if dw_g > 1e-12 {
            sherman_morrison_update(&mut self.gate_cov, &arm.row, self.dim, 1.0 / dw_g);
            if let Ok(c) = cholesky_lower_with_diagnostics(&self.gate_cov, self.dim, diag) {
                self.gate_chol = c;
            }
        }
    }
}

pub struct RealFeaturePool {
    pub dim: usize,
    pub main_end: usize,
    pub raw_rows: usize,
    pub unique_rows: usize,
    pub boards: Vec<usize>,
    pub rows: Vec<SparseRow>,
    pub fingerprint: u64,
}

fn extract_axes(r: &lablife_store::mp::MpAxisScoreRow) -> [&str; 12] {
    [
        &r.board,
        &r.hazard_move,
        &r.fresh_hex,
        &r.goal_swap,
        &r.sanctuary_slot,
        &r.sanctuary_mode,
        &r.luck,
        &r.philosophy_mode,
        &r.command,
        &r.stealth_mode,
        &r.charm_mode,
        &r.greed_reinvention,
    ]
}

pub async fn load_probability_sampled_mp_features(db_path: &Path) -> Result<RealFeaturePool> {
    let opts = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true);
    let mut conn = SqliteConnection::connect_with(&opts).await?;
    let mut tx = conn.begin().await?;
    let mut rows = SweepSqliteReader::read_measured_axis_scores(&mut tx).await?;
    tx.commit().await?;
    conn.close().await?;
    let raw_rows = rows.len();
    ensure!(raw_rows > 0, "empty mp-sweep axis rows");

    let row_key = |r: &lablife_store::mp::MpAxisScoreRow| extract_axes(r).join("|");
    rows.sort_by_key(row_key);
    // L4: deduplicate canonically on the reduced 12-axis vector before sampling so holdout
    // arms NEVER share exact features with active arms.
    let mut seen_keys = HashSet::with_capacity(rows.len());
    rows.retain(|r| seen_keys.insert(row_key(r)));
    let unique_rows = rows.len();

    let mut fp = 0xcbf2_9ce4_8422_2325u64;
    for r in &rows {
        fp = fnv1a_step(fp, row_key(r).as_bytes());
    }

    let mut vocab: BTreeMap<(usize, String), usize> = BTreeMap::new();
    for r in &rows {
        for (ax_i, val) in extract_axes(r).into_iter().enumerate() {
            let next_id = vocab.len() + 1;
            vocab.entry((ax_i, val.to_owned())).or_insert(next_id);
        }
    }
    let main_end = 1 + vocab.len();
    let dim = main_end + 8;

    let mut open_idx = Vec::new();
    let mut pm18_idx = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if r.board == "pm18" {
            pm18_idx.push(i);
        } else {
            open_idx.push(i);
        }
    }
    let mut rng = Mulberry32::new(0x55aa_1234);
    let sample_idxs = |src: &[usize], take: usize, rng: &mut Mulberry32| -> Vec<usize> {
        let mut copy = src.to_vec();
        let n = take.min(copy.len());
        let last = copy.len().saturating_sub(1);
        for i in 0..n {
            let j = i + (rng.next_f64() * ((copy.len() - i) as f64)).floor() as usize;
            copy.swap(i, j.min(last));
        }
        copy.truncate(n);
        copy
    };
    let mut chosen = sample_idxs(&open_idx, 1200, &mut rng);
    chosen.extend(sample_idxs(&pm18_idx, 600, &mut rng));

    let mut out_boards = Vec::with_capacity(chosen.len());
    let mut out_rows = Vec::with_capacity(chosen.len());
    for i in chosen {
        let r = &rows[i];
        let mut idx = vec![0u16];
        let mut val = vec![1.0f64];
        let axes = extract_axes(r);
        for (ax_i, v) in axes.iter().enumerate() {
            if let Some(&col) = vocab.get(&(ax_i, (*v).to_owned())) {
                idx.push(col as u16);
                val.push(1.0);
            }
        }
        let is_pm18 = usize::from(r.board == "pm18");
        if is_pm18 == 1 && r.stealth_mode == "white-only" {
            idx.push(main_end as u16);
            val.push(1.0);
        }
        if r.sanctuary_slot == "know-how" && r.philosophy_mode == "keep-goal-hand" {
            idx.push((main_end + 1) as u16);
            val.push(1.0);
        }
        if r.command == "hijack3" && r.greed_reinvention == "on" {
            idx.push((main_end + 2) as u16);
            val.push(1.0);
        }
        out_boards.push(is_pm18);
        out_rows.push(SparseRow { idx, val });
    }
    Ok(RealFeaturePool {
        dim,
        main_end,
        raw_rows,
        unique_rows,
        boards: out_boards,
        rows: out_rows,
        fingerprint: fp,
    })
}

pub struct MultiEnv {
    pub active_arms: Vec<MultiArmSpec>,
    pub holdout_arms: Vec<MultiArmSpec>,
}

pub fn build_multi_env(pool: &RealFeaturePool, env_id: u64, rho: f64) -> MultiEnv {
    let n_active = 450.min(pool.rows.len());
    let n_holdout = 200.min(pool.rows.len().saturating_sub(n_active));
    let n_total = n_active + n_holdout;
    let mut rng = Mulberry32::new(10_000 + (env_id as u32) * 31);
    let mut perm: Vec<usize> = (0..pool.rows.len()).collect();
    let last = perm.len().saturating_sub(1);
    for i in 0..n_total {
        let j = i + (rng.next_f64() * ((perm.len() - i) as f64)).floor() as usize;
        perm.swap(i, j.min(last));
    }

    let d = pool.dim;
    let mut b_ai = vec![0.0; d];
    let mut b_bgg = vec![0.0; d];
    let mut b_gate = vec![0.0; d];
    b_ai[0] = 75.0;
    b_bgg[0] = 7.52;
    b_gate[0] = 0.75;
    let s_rho = (1.0 - rho * rho).max(0.0).sqrt();
    for j in 1..d {
        let za = keyed_normal(env_id, j as u64, 10, 1);
        let zb = rho * za + s_rho * keyed_normal(env_id, j as u64, 10, 2);
        let zg = 0.45 * za + 0.893 * keyed_normal(env_id, j as u64, 10, 3);
        let mag = if j < pool.main_end { 1.35 } else { 2.4 };
        b_ai[j] = mag * za;
        b_bgg[j] = 0.032 * mag * zb;
        b_gate[j] = 0.45 * zg;
    }

    let mut all_arms = Vec::with_capacity(n_total);
    for (local_i, &src_i) in perm.iter().take(n_total).enumerate() {
        let row = pool.rows[src_i].clone();
        let players = PRIMARY_PLAYERS[local_i % PRIMARY_PLAYERS.len()];
        let cost_mult = PRODUCTION_COST_FACTOR[players];
        let mut t_ai = 0.0;
        let mut t_bgg = 0.0;
        let mut t_gate = 0.0;
        for (&c, &w) in row.idx.iter().zip(&row.val) {
            let ci = usize::from(c);
            t_ai += w * b_ai[ci];
            t_bgg += w * b_bgg[ci];
            t_gate += w * b_gate[ci];
        }
        let ra_res = keyed_normal(env_id, local_i as u64, 11, 1);
        let rb_res = rho * ra_res + s_rho * keyed_normal(env_id, local_i as u64, 11, 2);
        let rg_res = 0.45 * ra_res + 0.893 * keyed_normal(env_id, local_i as u64, 11, 3);
        t_ai += 1.4 * ra_res;
        t_bgg += 0.025 * rb_res;
        t_gate += 0.35 * rg_res;

        let mut block_ai = [0.0; 5];
        let mut block_bgg = [0.0; 5];
        let mut block_gate = [0.0; 5];
        let mut prev_n = 0usize;
        for st in 0..5 {
            let dn = (DEPTH_LADDER[st] - prev_n) as f64;
            prev_n = DEPTH_LADDER[st];
            let inv_s = 1.0 / dn.sqrt();
            let za = keyed_normal(env_id, local_i as u64, 20 + st as u64, 1);
            let zb = rho * za + s_rho * keyed_normal(env_id, local_i as u64, 20 + st as u64, 2);
            let zg = 0.4 * za + 0.916 * keyed_normal(env_id, local_i as u64, 20 + st as u64, 3);
            block_ai[st] = t_ai + BASE_NOISE_AI * inv_s * za;
            block_bgg[st] = t_bgg + BASE_NOISE_BGG * inv_s * zb;
            block_gate[st] = t_gate + BASE_NOISE_GATE * inv_s * zg;
        }
        all_arms.push(MultiArmSpec {
            board_group: pool.boards[src_i],
            players,
            row,
            cost_mult,
            true_ai: t_ai,
            true_bgg: t_bgg,
            true_gate: t_gate,
            block_ai,
            block_bgg,
            block_gate,
        });
    }
    let holdout_arms = all_arms.split_off(n_active);
    MultiEnv {
        active_arms: all_arms,
        holdout_arms,
    }
}
