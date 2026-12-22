//! Pure zero-I/O Bayesian surrogate, uncapped mixed-radix Cartesian space,
//! CSR sparse weighted ridge regression, and tempered two-part weighted-random
//! batch acquisition core.

use crate::v7_lab::{V7Axes, V7LabRow, build_ruleset_from_axes, count_rules_weight};
use labyrinth_rules::types::{RulesetConfig, TurnOrderMode};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const EXACT_ENUM_THRESHOLD: usize = 5_000;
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
    Pm0,
}

impl BoardId {
    pub const ALL: [Self; 4] = [Self::Open, Self::Pm18, Self::Pm9, Self::Pm0];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Pm18 => "pm18",
            Self::Pm9 => "pm9",
            Self::Pm0 => "pm0",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Pm18 => "PM18",
            Self::Pm9 => "PM9",
            Self::Pm0 => "PM0",
        }
    }

    #[must_use]
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "pm18" => Some(Self::Pm18),
            "pm9" => Some(Self::Pm9),
            "pm0" => Some(Self::Pm0),
            _ => None,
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
    pub target_ladders: Vec<String>,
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
    pub target_ladders: Vec<TargetLadderOption>,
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
    pub use_cont_target: bool,
    pub cont_target_center: f64,
    pub cont_target_scale: f64,
    pub interactions: Vec<FeatureInteractionSpec>,
}

#[derive(Debug, Clone)]
pub struct SparseRow {
    pub idx: Vec<u8>,
    pub val: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct CsrMatrix {
    pub n_rows: usize,
    pub dim: usize,
    pub offsets: Vec<usize>,
    pub idx_buf: Vec<u8>,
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
pub fn is_zero_void_hazard(hazards: &str) -> bool {
    matches!(
        hazards,
        "canonical" | "mismatch-only" | "dead-end-only" | "zero-stakes"
    )
}

#[must_use]
pub fn semantic_cell_key(axes: &V7Axes, players: usize, target: i16) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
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
        players,
        target
    )
}

#[must_use]
pub fn resolve_auto_targets(turn_order: &str, hazards: &str, offset: i16) -> [i16; 7] {
    let to_enum = match turn_order {
        "move-first" => TurnOrderMode::MoveThenPlay,
        "play-move-power" => TurnOrderMode::PlayMovePower,
        _ => TurnOrderMode::ChoicePerTurn,
    };
    let (mp, de, vp) = match hazards {
        "physical-only" => (0, -1, -1),
        "mismatch-only" => (-1, 0, 0),
        "all-three" => (-1, -1, -1),
        "dead-end-only" => (0, -1, 0),
        "mismatch-void" => (-1, 0, -1),
        "void-only" => (0, 0, -1),
        "zero-stakes" => (0, 0, 0),
        _ => (-1, -1, 0),
    };
    let max_t = if offset > 0 { 20 } else { 18 };
    let mut out = [0i16; 7];
    for (p, slot) in out.iter_mut().enumerate().skip(2) {
        let vel_adj: i16 = match (turn_order, p) {
            ("move-first", 6) => 1,
            ("move-first", 5) | ("play-move-power", 4) => -1,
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
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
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
        "command" => &ax.command,
        "deck_exhaustion" => effective_deck_exhaustion(&ax.deck_exhaustion),
        _ => "",
    }
}

#[must_use]
pub fn eval_feature_sparse(
    spec: &FeaturePlanSpec,
    ax: &V7Axes,
    targets_by_p: &[i16; 7],
    ladder_id: &str,
) -> SparseRow {
    let mut idx = Vec::with_capacity(24);
    let mut val = Vec::with_capacity(24);
    idx.push(0u8);
    val.push(1.0);
    let mut col = 1usize;

    let mut push_one_hot = |list: &[String], actual: &str| {
        if let Some(pos) = list.iter().position(|s| s == actual) {
            idx.push((col + pos) as u8);
            val.push(1.0);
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

    push_one_hot(&spec.boards, &ax.board);
    push_one_hot(&spec.turns, &ax.turn_order);
    push_one_hot(&spec.hazards, &ax.hazards);
    push_one_hot(&spec.voids, &ax.void_rule);
    push_one_hot(&spec.hmoves, &ax.hazard_move);
    push_one_hot(&spec.lucks, &ax.luck);
    push_one_hot(&spec.sks, &sk_key);
    push_one_hot(&spec.cmds, &ax.command);
    push_one_hot(&spec.decks, deck_key);
    push_one_hot(&spec.ladders, ladder_id);

    if spec.use_cont_target {
        let mt = f64::from(
            targets_by_p[2] + targets_by_p[3] + targets_by_p[4] + targets_by_p[5] + targets_by_p[6],
        ) / 5.0;
        let z = (mt - spec.cont_target_center) / spec.cont_target_scale;
        if z != 0.0 {
            idx.push(col as u8);
            val.push(z);
        }
        col += 1;
    }

    for (i, it) in spec.interactions.iter().enumerate() {
        if read_axis_for_interaction(ax, &it.a_axis) == it.a_val
            && read_axis_for_interaction(ax, &it.b_axis) == it.b_val
        {
            idx.push((col + i) as u8);
            val.push(1.0);
        }
    }

    SparseRow { idx, val }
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

fn cholesky_invert(a_in: &[f64], d: usize) -> Vec<f64> {
    let mut l = vec![0.0f64; d * d];
    for i in 0..d {
        for j in 0..=i {
            let mut sum = a_in[i * d + j];
            for k in 0..j {
                sum -= l[i * d + k] * l[j * d + k];
            }
            l[i * d + j] = if i == j {
                sum.max(1e-9).sqrt()
            } else {
                sum / l[j * d + j]
            };
        }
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
    inv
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
                let r_loo = r / (1.0 - hii).max(0.15);
                loo_var_sum += r_loo * r_loo;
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
    pub active_ladders: Vec<TargetLadderOption>,
    pub feature_plan: FeaturePlanSpec,
    pub per_board_total: usize,
    pub total_configs: usize,

    board_set: HashSet<BoardId>,
    turn_set: HashSet<String>,
    hv_map: HashMap<(String, String), usize>,
    hm_set: HashSet<String>,
    luck_set: HashSet<String>,
    sk_by_key: HashMap<String, usize>,
    cmd_set: HashSet<String>,
    deck_set: HashSet<String>,
    ladder_by_id: HashMap<String, usize>,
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

        let mut ladder_catalog: HashMap<&str, &TargetLadderOption> = HashMap::new();
        for l in &sweep_cfg.target_ladders {
            ladder_catalog.insert(l.id.as_str(), l);
        }
        let mut active_ladders = Vec::new();
        let mut ladder_by_id = HashMap::new();
        for id in dedup_strings(&sweep_cfg.axes.target_ladders) {
            if let Some(lad) = ladder_catalog.get(id.as_str()) {
                ladder_by_id.insert(lad.id.clone(), active_ladders.len());
                active_ladders.push((*lad).clone());
            }
        }
        if active_ladders.is_empty() {
            return Err("SweepConfig has zero valid active target_ladders".to_owned());
        }

        let mut hazard_void_pairs = Vec::new();
        let mut hv_map = HashMap::new();
        for hazards in dedup_strings(&sweep_cfg.axes.hazards) {
            for void_rule in dedup_strings(&sweep_cfg.axes.void_rule) {
                let coherent = !(void_rule == "optional-swap" && is_zero_void_hazard(&hazards));
                if sweep_cfg.constraints.require_coherent && !coherent {
                    continue;
                }
                hv_map.insert(
                    (hazards.clone(), void_rule.clone()),
                    hazard_void_pairs.len(),
                );
                hazard_void_pairs.push(HazardVoidPair {
                    hazards: hazards.clone(),
                    void_rule,
                    coherent,
                });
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
        let active_slots =
            dedup_strings(&sk_combos.iter().map(|s| s.slot.clone()).collect::<Vec<_>>());

        let mut t_min = f64::INFINITY;
        let mut t_max = f64::NEG_INFINITY;
        for to in &turns {
            for hz in &active_hazards {
                for lad in &active_ladders {
                    let t = resolve_targets(to, hz, lad);
                    let mt = f64::from(t[2] + t[3] + t[4] + t[5] + t[6]) / 5.0;
                    t_min = t_min.min(mt);
                    t_max = t_max.max(mt);
                }
            }
        }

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
        let ladders_s: Vec<String> = active_ladders
            .iter()
            .skip(1)
            .take(7)
            .map(|l| l.id.clone())
            .collect();
        let use_cont_target = (t_max - t_min) > 0.25;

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
            + ladders_s.len()
            + usize::from(use_cont_target);

        let slots_s: Vec<String> = active_slots.iter().skip(1).cloned().collect();
        let mut group_a: Vec<(&str, &str)> = Vec::new();
        for v in &voids_s {
            group_a.push(("void_rule", v.as_str()));
        }
        for v in &hmoves_s {
            group_a.push(("hazard_move", v.as_str()));
        }
        for v in &turns_s {
            group_a.push(("turn_order", v.as_str()));
        }
        for v in hazards_s.iter().take(4) {
            group_a.push(("hazards", v.as_str()));
        }
        for v in &boards_s {
            group_a.push(("board", v.as_str()));
        }

        let mut group_b: Vec<(&str, &str)> = Vec::new();
        for v in &lucks_s {
            group_b.push(("luck", v.as_str()));
        }
        for v in &slots_s {
            group_b.push(("sanctuary_slot", v.as_str()));
        }
        for v in cmds_s.iter().take(3) {
            group_b.push(("command", v.as_str()));
        }
        for v in &hmoves_s {
            group_b.push(("hazard_move", v.as_str()));
        }

        let max_inter = 96usize.saturating_sub(main_end);
        let mut interactions = Vec::with_capacity(max_inter);
        'outer: for &(aa, av) in &group_a {
            for &(ba, bv) in &group_b {
                if interactions.len() >= max_inter {
                    break 'outer;
                }
                if aa == ba {
                    continue;
                }
                interactions.push(FeatureInteractionSpec {
                    a_axis: aa.to_owned(),
                    a_val: av.to_owned(),
                    b_axis: ba.to_owned(),
                    b_val: bv.to_owned(),
                });
            }
        }

        let feature_plan = FeaturePlanSpec {
            version: 1,
            dim: main_end + interactions.len(),
            main_end,
            boards: boards_s,
            turns: turns_s,
            hazards: hazards_s,
            voids: voids_s,
            hmoves: hmoves_s,
            lucks: lucks_s,
            sks: sks_s,
            cmds: cmds_s,
            decks: decks_s,
            ladders: ladders_s,
            use_cont_target,
            cont_target_center: 18.6,
            cont_target_scale: 4.0,
            interactions,
        };

        let per_board_total = turns.len()
            * hazard_void_pairs.len()
            * hmoves.len()
            * lucks.len()
            * sk_combos.len()
            * cmds.len()
            * decks.len()
            * active_ladders.len();
        let total_configs = per_board_total * boards.len();
        let coprime_stride = pick_coprime_stride(per_board_total);

        let turn_set = turns.iter().cloned().collect();
        let hm_set = hmoves.iter().cloned().collect();
        let luck_set = lucks.iter().cloned().collect();
        let cmd_set = cmds.iter().cloned().collect();
        let deck_set = decks.iter().cloned().collect();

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
            active_ladders,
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
            ladder_by_id,
            coprime_stride,
        })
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
        ladder: &TargetLadderOption,
    ) -> GridConfig {
        let targets_by_p = resolve_targets(turn_order, &hv.hazards, ladder);
        let eff_deck = effective_deck_exhaustion(deck_exhaustion);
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
            target_offset: if ladder.mode == "auto" {
                ladder.auto_offset.unwrap_or(0)
            } else {
                0
            },
            deck_exhaustion: if eff_deck == "no-reshuffle-sd" {
                "no-reshuffle-sd".to_owned()
            } else {
                String::new()
            },
        };
        axes.rules_weight = count_rules_weight(&axes);

        let is_legacy = turn_order == "choice"
            && hv.hazards == "physical-only"
            && eff_deck == "reshuffle"
            && ladder.id == "2p24-3p20-4p18-5p16-6p15";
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
            _ => "rh",
        };
        let id = if is_legacy {
            format!(
                "v9-{}-{v_slug}-{hm_slug}-{lk_slug}-{}-{command}",
                board.as_str(),
                sk.slug
            )
        } else {
            let nosd = if eff_deck == "no-reshuffle-sd" {
                "-nosd"
            } else {
                ""
            };
            format!(
                "v9-{}-{turn_order}-{}-{v_slug}-{hm_slug}-{lk_slug}-{}-{command}{nosd}-{}",
                board.as_str(),
                hv.hazards,
                sk.slug,
                ladder.id
            )
        };
        let target_seg = target_segment_for(ladder);
        let key = full_key(&axes, &target_seg);
        let kh_part = if sk.kh_ov.is_empty() {
            String::new()
        } else {
            format!("({})", sk.kh_ov)
        };
        let deck_part = if eff_deck == "no-reshuffle-sd" {
            " · no-reshuffle"
        } else {
            ""
        };
        let label = format!(
            "{} · {turn_order} · {} · {} · {hazard_move} · {luck} · {}:{}{kh_part} · {command}{deck_part} · T:{}/{}/{}/{}/{}",
            board.label(),
            hv.hazards,
            hv.void_rule,
            sk.slot,
            sk.mode,
            targets_by_p[2],
            targets_by_p[3],
            targets_by_p[4],
            targets_by_p[5],
            targets_by_p[6]
        );
        let ruleset = build_ruleset_from_axes(&axes);
        let sparse = eval_feature_sparse(&self.feature_plan, &axes, &targets_by_p, &ladder.id);
        GridConfig {
            idx: 0,
            id,
            key,
            label,
            board,
            ladder_id: ladder.id.clone(),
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
        let i_lad = rem % self.active_ladders.len();
        rem /= self.active_ladders.len();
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
            &self.active_ladders[i_lad],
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
        if segs.len() != 12 {
            return None;
        }
        let board = BoardId::from_str_opt(segs[0])?;
        if !self.board_set.contains(&board) || !self.turn_set.contains(segs[1]) {
            return None;
        }
        let hv_idx = *self.hv_map.get(&(segs[2].to_owned(), segs[3].to_owned()))?;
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
        if !self.deck_set.contains(eff_deck) {
            return None;
        }
        let target_seg = segs[11];
        let lad_idx = if let Some((_, lid)) = target_seg.split_once("-to-") {
            *self.ladder_by_id.get(lid)?
        } else if let Ok(off) = target_seg.parse::<i16>() {
            self.active_ladders
                .iter()
                .position(|l| l.mode == "auto" && l.auto_offset.unwrap_or(0) == off)?
        } else {
            return None;
        };
        Some(self.make_config(
            board,
            segs[1],
            &self.hazard_void_pairs[hv_idx],
            segs[4],
            segs[5],
            &self.sk_combos[sk_idx],
            segs[8],
            eff_deck,
            &self.active_ladders[lad_idx],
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
            let Some(&hv_idx) = self.hv_map.get(&(ax.hazards.clone(), ax.void_rule.clone())) else {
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
            if !self.deck_set.contains(eff_deck) {
                continue;
            }
            for lad in &self.active_ladders {
                let targets = resolve_targets(&ax.turn_order, &ax.hazards, lad);
                if targets[row.players] != row.target {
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
                    lad,
                );
                out.entry(cfg.key.clone()).or_insert(cfg);
            }
        }
        out.into_values().collect()
    }

    #[must_use]
    pub fn one_edit_neighbors(&self, cfg: &GridConfig) -> Vec<GridConfig> {
        let ax = &cfg.axes;
        let Some(&hv_idx) = self.hv_map.get(&(ax.hazards.clone(), ax.void_rule.clone())) else {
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
        let Some(&lad_idx) = self.ladder_by_id.get(&cfg.ladder_id) else {
            return Vec::new();
        };
        let hv_cur = &self.hazard_void_pairs[hv_idx];
        let sk_cur = &self.sk_combos[sk_idx];
        let lad_cur = &self.active_ladders[lad_idx];
        let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);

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
                    lad_cur,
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
                    lad_cur,
                ));
            }
        }
        for hv in &self.hazard_void_pairs {
            if (hv.hazards == ax.hazards || hv.void_rule == ax.void_rule)
                && (hv.hazards != ax.hazards || hv.void_rule != ax.void_rule)
            {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    lad_cur,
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
                    lad_cur,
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
                    lad_cur,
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
                    lad_cur,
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
                    lad_cur,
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
                    lad_cur,
                ));
            }
        }
        for lad in &self.active_ladders {
            if lad.id != cfg.ladder_id {
                push(self.make_config(
                    cfg.board,
                    &ax.turn_order,
                    hv_cur,
                    &ax.hazard_move,
                    &ax.luck,
                    sk_cur,
                    &ax.command,
                    eff_deck,
                    lad,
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
    "dual_const",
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
    (0.0, 1.2),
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
    0.14, 0.14, 0.06, 0.025, 4.5, 9.0, 0.05, 0.04, 0.7, 0.08, 0.25, 0.05, 0.04, 0.05, 0.04, 0.08,
    0.025, 0.45, 0.35, 0.2, 0.7, 0.8,
];

pub const METRIC_DEFAULTS: [f64; NUM_METRICS] = [
    0.45, 0.55, 0.25, 0.08, 38.0, 62.0, 0.05, 0.05, 2.5, 0.5, 1.7, 0.05, 0.05, 0.05, 0.05, 0.35,
    0.05, 1.6, 0.05, 0.05, 0.05, 0.05,
];

#[must_use]
pub fn row_to_metrics(r: &V7LabRow) -> [f64; NUM_METRICS] {
    let fair = 1.0 / (r.players as f64);
    let null_seat_se = ((fair * (1.0 - fair)) / (r.games_per_match.max(1) as f64)).sqrt();
    [
        f64::from(r.exp_minus_clb_rank),
        f64::from(r.clb_minus_pol_rank),
        f64::from(r.avg_kl_policy_prior),
        f64::from(r.avg_q_spread),
        f64::from(r.avg_turns),
        f64::from(r.p95_turns),
        f64::from(r.turns_cv),
        f64::from(r.sd_rate) + f64::from(r.draw_rate),
        f64::from(r.avg_late_lead_changes),
        f64::from(r.second_half_close_tension),
        f64::from(r.midpoint_leader_conversion_lift),
        f64::from(r.avg_runner_up_margin),
        f64::from(r.unclamped_punished_turn_rate),
        2.0 * f64::from(r.dual_purpose_turn_rate) + f64::from(r.constructive_turn_rate),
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
pub fn sampling_se_for_metric(
    idx: usize,
    u: &crate::bayes_worker::CellUncertaintySummary,
    players: usize,
) -> f64 {
    let n = (u.games_per_match.max(1)) as f64;
    let sqrt_n = n.sqrt();
    let beta_se = |cnt: u64, den: u64| -> f64 {
        let p_hat = ((cnt as f64) + 0.5) / ((den as f64) + 1.0);
        ((p_hat * (1.0 - p_hat)) / ((den as f64) + 2.0)).sqrt()
    };
    match idx {
        0 => {
            if let Some(se) = u.ec_gap_se
                && u.ec_block_count >= 3
            {
                se.max(0.015)
            } else {
                let d = if u.ec_block_count > 0 {
                    u.ec_block_count as f64
                } else {
                    (n / 3.0).max(1.0)
                };
                0.42 / d.sqrt()
            }
        }
        1 => {
            if let Some(se) = u.cp_gap_se
                && u.cp_block_count >= 3
            {
                se.max(0.015)
            } else {
                let d = if u.cp_block_count > 0 {
                    u.cp_block_count as f64
                } else {
                    (n / 3.0).max(1.0)
                };
                0.36 / d.sqrt()
            }
        }
        2 => u.kl_se.map_or(0.08 / sqrt_n, |s| s.max(0.004)),
        3 => u.q_spread_se.map_or(0.035 / sqrt_n, |s| s.max(0.002)),
        4 => u.turns_se.map_or(10.0 / sqrt_n, |s| s.max(0.25)),
        5 => u.turns_se.map_or(10.0 / sqrt_n, |s| s.max(0.25)) * 2.1,
        6 => 0.14 / sqrt_n,
        7 => beta_se(
            u64::from(u.sd_count + u.draw_count),
            u.games_per_match.max(1) as u64,
        ),
        8 => u.late_lc_se.map_or(2.1 / sqrt_n, |s| s.max(0.05)),
        9 => u.close_2nd_se.map_or(0.24 / sqrt_n, |s| s.max(0.01)),
        10 => 0.65 / sqrt_n,
        11 => u.ru_margin_se.map_or(0.14 / sqrt_n, |s| s.max(0.008)),
        12 => beta_se(u.unclamp_tot, u.pturn_tot.max(1)),
        13 => 0.12 / sqrt_n,
        14 => {
            let fair = 1.0 / (players as f64);
            ((fair * (1.0 - fair)) / n).sqrt() * 0.85
        }
        15 => 0.18 / sqrt_n,
        16 => {
            if u.max_fizzle_den >= 10 {
                beta_se(u.max_fizzle_num, u.max_fizzle_den)
            } else {
                0.02
            }
        }
        17 => 1.1 / sqrt_n,
        18 => beta_se(u.vvl_tot, u.mv_tot.max(1)) * 100.0,
        19 => beta_se(u.ded_tot, u.mv_tot.max(1)) * 100.0,
        20 => u.dead_ends_se.map_or(1.5 / sqrt_n, |s| s.max(0.04)),
        _ => u.voids_se.map_or(1.6 / sqrt_n, |s| s.max(0.04)),
    }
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
pub fn score_cell_ai(m: &[f64; NUM_METRICS], players: usize) -> AiCellScore {
    let s_ec = ((m[0] - 0.08) / 0.42).clamp(0.0, 1.0);
    let s_cp = ((m[1] - 0.12) / 0.48).clamp(0.0, 1.0);
    let s_kl = band(m[2], 0.08, 0.55, 0.15);
    let s_qs = band(m[3] * (players as f64) * 0.5, 0.025, 0.25, 0.025);
    let sk = (s_ec * 35.0 + s_cp * 25.0 + s_kl * 20.0 + s_qs * 20.0).clamp(0.0, 100.0);

    let rpp = m[4] / (players as f64);
    let (rpp_lo, rpp_hi) = match players {
        2 => (14.0, 24.0),
        3 => (11.0, 18.0),
        4 => (9.0, 15.0),
        5 => (7.5, 13.0),
        _ => (6.5, 11.0),
    };
    let s_tot_t = band(m[4], 34.0, 58.0, 24.0);
    let s_rpp = band(rpp, rpp_lo, rpp_hi, 6.0);
    let p95_knee = 72.0 + 5.0 * (players.saturating_sub(4) as f64);
    let s_p95 = (1.0 - (m[5] - p95_knee).max(0.0) / 40.0).clamp(0.0, 1.0);
    let s_cv = (1.0 - (m[6] - 0.32).max(0.0) / 0.3).clamp(0.0, 1.0);
    let s_clean = (1.0 - (m[7] - 0.05).max(0.0) / 0.25).clamp(0.0, 1.0);
    let pc = (s_tot_t * 24.0 + s_rpp * 20.0 + s_p95 * 16.0 + s_cv * 12.0 + s_clean * 28.0)
        .clamp(0.0, 100.0);

    let s_late = band(m[8], 1.2, 5.5, 2.0);
    let s_close = band(m[9], 0.3, 0.85, 0.25);
    let s_mid = band(m[10], 1.3, 2.3, 0.7);
    let s_ru = (1.0 - (m[11] - 0.22).max(0.0) / 0.3).clamp(0.0, 1.0);
    let s_loss = (1.0 - (m[12] - 0.32).max(0.0) / 0.35).clamp(0.0, 1.0);
    let s_dual = (m[13] - 0.2).clamp(0.0, 0.55) / 0.55;
    let ar = (s_late * 22.0
        + s_close * 20.0
        + s_mid * 18.0
        + s_ru * 15.0
        + s_loss * 15.0
        + s_dual * 10.0)
        .clamp(0.0, 100.0);

    let s_seat = (1.0 - (m[14] - 0.04).max(0.0) / 0.16).clamp(0.0, 1.0);
    let s_hp = ((m[15] - 0.18) / 0.18).clamp(0.0, 1.0);
    let s_fz = (1.0 - (m[16] - 0.02).max(0.0) / 0.1).clamp(0.0, 1.0);
    let s_bt = (1.0 - (m[17] - 1.5).max(0.0) / 2.5).clamp(0.0, 1.0);
    let fr = (s_seat * 30.0 + s_hp * 25.0 + s_fz * 25.0 + s_bt * 20.0).clamp(0.0, 100.0);

    let p95_gate = 108.0 + 4.0 * (players.saturating_sub(4) as f64);
    let rpp_gate = match players {
        2 => 10.0,
        3 => 8.0,
        4 => 6.5,
        5 => 5.5,
        _ => 4.8,
    };
    let ok = m[7] <= 0.2
        && m[18] <= 3.5
        && m[19] <= 5.0
        && m[16] <= 0.1
        && m[5] <= p95_gate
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
