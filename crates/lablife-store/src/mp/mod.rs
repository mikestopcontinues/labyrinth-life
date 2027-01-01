//! Multiplayer sweep SQLite WAL store (`meta`, `runs`, `configs`, `surrogate_models`
//! with packed `f32` BLOBs, and `target_curves`).

mod reader;
mod writer;

pub use reader::SweepSqliteReader;
pub use writer::SweepSqliteWriter;

use crate::error::{StoreError, StoreResult};
use lablife_core::{
    FNV1A_64_OFFSET, RULESET_SCHEMA_VERSION, fnv1a_64_bytes, fnv1a_64_mix as fnv_mix_u64,
};

/// Safe chunk size for dynamic SQLite `IN (?, ?, ...)` clauses (well below SQLite's bind limit).
pub const IN_CLAUSE_CHUNK_SIZE: usize = 256;

/// `meta` key recording the MP sweep SQLite schema version (`v13` / `RULESET_SCHEMA_VERSION = 4`).
pub const MP_SWEEP_SCHEMA_META_KEY: &str = "schemaVersion";

/// Canonical MP sweep SQLite schema version (mirrors `lablife_core::RULESET_SCHEMA_VERSION`).
pub const MP_SWEEP_SCHEMA_VERSION: u32 = RULESET_SCHEMA_VERSION;

#[derive(Debug, Clone)]
pub struct SqliteConfigRow {
    pub key: String,
    pub id: String,
    pub label: String,
    pub board: String,
    pub hazard_move: String,
    pub fresh_hex: String,
    pub goal_swap: String,
    pub sanctuary_slot: String,
    pub sanctuary_mode: String,
    pub luck: String,
    pub philosophy_mode: String,
    pub command: String,
    pub stealth_mode: String,
    pub charm_mode: String,
    pub chapters_mode: String,
    pub side_hustle_mode: String,
    pub greed_reinvention: String,
    pub target_seg: String,
    pub source: &'static str,
    pub coherent: i32,
    pub ok_all: i32,
    pub joint_pareto_std: i32,
    pub avg_n: i32,
    pub eb246: f64,
    pub eb5: f64,
    pub raw_ai: f64,
    pub coalition: f64,
    pub joint_score: f64,
    pub joint_score_5p: f64,
    pub loss_pct: f64,
    pub ded: f64,
    pub teach_min: f64,
    pub acq_score: f64,
    pub tags_json: String,
    pub axes_json: String,
    pub ai_json: String,
    pub audience_summary_json: String,
    pub bayes_json: String,
    pub detail_json: String,
}

/// Summary projection of `configs` read by `lablife-labd` (`/api/rules`, `/api/rules/tuner`).
#[derive(Debug, Clone)]
pub struct SqliteConfigSummaryRow {
    pub key: String,
    pub id: String,
    pub label: String,
    pub coherent: bool,
    pub ok_all: bool,
    pub joint_pareto_std: bool,
    pub joint_score: f64,
    pub joint_score_5p: f64,
    pub tags_json: String,
    pub axes_json: String,
    pub ai_json: String,
    pub audience_summary_json: String,
    pub bayes_json: Option<String>,
}

/// Compact axis + score projection of measured coherent `configs` rows (`avg_n >= 1`,
/// zero JSON parsing) used for unconfounded marginal option-family performance estimates.
#[derive(Debug, Clone)]
pub struct MpAxisScoreRow {
    pub board: String,
    pub hazard_move: String,
    pub fresh_hex: String,
    pub goal_swap: String,
    pub sanctuary_slot: String,
    pub sanctuary_mode: String,
    pub luck: String,
    pub philosophy_mode: String,
    pub command: String,
    pub stealth_mode: String,
    pub charm_mode: String,
    pub chapters_mode: String,
    pub side_hustle_mode: String,
    pub greed_reinvention: String,
    pub avg_n: i64,
    pub joint_score_5p: f64,
}

#[derive(Debug, Clone)]
pub struct SqliteSurrogateRow {
    pub players: i32,
    pub metric: String,
    pub dim: i32,
    pub n_obs: i32,
    pub tau2: f64,
    pub grand_mean: f64,
    pub beta_f32: Vec<u8>,
    pub cov_upper_f32: Option<Vec<u8>>,
}

/// Validated, unpacked surrogate model row loaded from `surrogate_models` without coupling
/// `lablife-store` to `lablife-lab` surrogate types.
#[derive(Debug, Clone)]
pub struct StoredSurrogateModel {
    pub players: i32,
    pub metric: String,
    pub dim: usize,
    pub n_obs: usize,
    pub tau2: f64,
    pub grand_mean: f64,
    pub beta: Vec<f64>,
    pub cov_beta: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct SqliteTargetCurveRow {
    pub config_key: String,
    pub players: i32,
    pub target: i32,
    pub n: i32,
    pub is_opt: i32,
    pub pm: f64,
    pub se: f64,
    pub ci90_lo: f64,
    pub ci90_hi: f64,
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

/// Decoded `target_curves` point returned by `SweepSqliteReader::read_target_curves_by_keys`.
#[derive(Debug, Clone)]
pub struct MpTargetCurveRecord {
    pub players: i64,
    pub target: i64,
    pub n: i64,
    pub is_opt: bool,
    pub pm: f64,
    pub se: f64,
    pub ci90_lo: f64,
    pub ci90_hi: f64,
    pub turns: f64,
    pub p95: Option<f64>,
    pub sd_pct: f64,
    pub skill: f64,
    pub pacing: f64,
    pub arc: f64,
    pub fairness: f64,
    pub loss_pct: f64,
    pub p_ok: f64,
    pub bgg_delta: Option<f64>,
    pub joint_p: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishSummary {
    pub seq: i64,
    pub dirty_configs: usize,
    pub dirty_curves: usize,
}

#[inline]
fn fnv_mix_bytes(h: u64, bytes: &[u8]) -> u64 {
    let h = fnv_mix_u64(h, bytes.len() as u64);
    fnv_mix_u64(h, fnv1a_64_bytes(bytes))
}

pub(super) fn hash_config_row(c: &SqliteConfigRow) -> u64 {
    let mut h: u64 = FNV1A_64_OFFSET;
    h = fnv_mix_bytes(h, c.id.as_bytes());
    h = fnv_mix_bytes(h, c.label.as_bytes());
    h = fnv_mix_bytes(h, c.source.as_bytes());
    h = fnv_mix_u64(h, c.coherent as u64);
    h = fnv_mix_u64(h, c.ok_all as u64);
    h = fnv_mix_u64(h, c.joint_pareto_std as u64);
    h = fnv_mix_u64(h, c.avg_n as u64);
    h = fnv_mix_u64(h, c.eb246.to_bits());
    h = fnv_mix_u64(h, c.eb5.to_bits());
    h = fnv_mix_u64(h, c.raw_ai.to_bits());
    h = fnv_mix_u64(h, c.coalition.to_bits());
    h = fnv_mix_u64(h, c.joint_score.to_bits());
    h = fnv_mix_u64(h, c.joint_score_5p.to_bits());
    h = fnv_mix_u64(h, c.loss_pct.to_bits());
    h = fnv_mix_u64(h, c.ded.to_bits());
    h = fnv_mix_u64(h, c.teach_min.to_bits());
    h = fnv_mix_u64(h, c.acq_score.to_bits());
    h = fnv_mix_bytes(h, c.tags_json.as_bytes());
    h = fnv_mix_bytes(h, c.axes_json.as_bytes());
    h = fnv_mix_bytes(h, c.ai_json.as_bytes());
    h = fnv_mix_bytes(h, c.audience_summary_json.as_bytes());
    h = fnv_mix_bytes(h, c.bayes_json.as_bytes());
    h = fnv_mix_bytes(h, c.detail_json.as_bytes());
    h
}

pub(super) fn hash_curve_row(h: u64, tc: &SqliteTargetCurveRow) -> u64 {
    let mut h = fnv_mix_u64(h, tc.players as u64);
    h = fnv_mix_u64(h, tc.target as u64);
    h = fnv_mix_u64(h, tc.n as u64);
    h = fnv_mix_u64(h, tc.is_opt as u64);
    h = fnv_mix_u64(h, tc.pm.to_bits());
    h = fnv_mix_u64(h, tc.se.to_bits());
    h = fnv_mix_u64(h, tc.ci90_lo.to_bits());
    h = fnv_mix_u64(h, tc.ci90_hi.to_bits());
    h = fnv_mix_u64(h, tc.turns.to_bits());
    h = fnv_mix_u64(h, tc.p95.to_bits());
    h = fnv_mix_u64(h, tc.sd_pct.to_bits());
    h = fnv_mix_u64(h, tc.skill.to_bits());
    h = fnv_mix_u64(h, tc.pacing.to_bits());
    h = fnv_mix_u64(h, tc.arc.to_bits());
    h = fnv_mix_u64(h, tc.fairness.to_bits());
    h = fnv_mix_u64(h, tc.loss_pct.to_bits());
    h = fnv_mix_u64(h, tc.p_ok.to_bits());
    h = fnv_mix_u64(h, tc.bgg_delta.to_bits());
    fnv_mix_u64(h, tc.joint_p.to_bits())
}

pub(super) fn decode_beta_f32(bytes: &[u8], dim: usize) -> StoreResult<Vec<f64>> {
    let expected = dim.saturating_mul(4);
    if bytes.len() != expected {
        return Err(StoreError::InvalidData(format!(
            "beta_f32 byte length {} != expected {expected} (dim={dim})",
            bytes.len()
        )));
    }
    let mut out = Vec::with_capacity(dim);
    for chunk in bytes.as_chunks::<4>().0 {
        let v = f64::from(f32::from_le_bytes(*chunk));
        if !v.is_finite() {
            return Err(StoreError::InvalidData(
                "non-finite value in unpacked beta_f32".to_owned(),
            ));
        }
        out.push(v);
    }
    Ok(out)
}

pub(super) fn decode_cov_upper_f32(bytes: &[u8], dim: usize) -> StoreResult<Vec<f64>> {
    let expected = dim
        .checked_mul(dim + 1)
        .map_or(usize::MAX, |n| (n / 2).saturating_mul(4));
    if bytes.len() != expected {
        return Err(StoreError::InvalidData(format!(
            "cov_upper_f32 byte length {} != expected {expected} (dim={dim})",
            bytes.len()
        )));
    }
    let mut cov = vec![0.0f64; dim * dim];
    let mut cursor = 0usize;
    let chunks = bytes.as_chunks::<4>().0;
    for i in 0..dim {
        for j in i..dim {
            let v = f64::from(f32::from_le_bytes(chunks[cursor]));
            if !v.is_finite() {
                return Err(StoreError::InvalidData(format!(
                    "non-finite value in unpacked cov_upper_f32 at ({i},{j})"
                )));
            }
            cov[i * dim + j] = v;
            cov[j * dim + i] = v;
            cursor += 1;
        }
    }
    Ok(cov)
}

/// Validates that every float bound to SQLite (`configs`, `surrogate_models`, `target_curves`)
/// is finite (no `NaN` or `±Inf`) BEFORE opening the write transaction.
pub fn validate_snapshot_finite(
    configs: &[SqliteConfigRow],
    surrogates: &[SqliteSurrogateRow],
    target_curves: &[SqliteTargetCurveRow],
) -> StoreResult<()> {
    for c in configs {
        let fields = [
            ("eb246", c.eb246),
            ("eb5", c.eb5),
            ("raw_ai", c.raw_ai),
            ("coalition", c.coalition),
            ("joint_score", c.joint_score),
            ("joint_score_5p", c.joint_score_5p),
            ("loss_pct", c.loss_pct),
            ("ded", c.ded),
            ("teach_min", c.teach_min),
            ("acq_score", c.acq_score),
        ];
        for (name, val) in fields {
            if !val.is_finite() {
                return Err(StoreError::Validation(format!(
                    "non-finite {name}={val} in SqliteConfigRow key={}",
                    c.key
                )));
            }
        }
    }
    for s in surrogates {
        if !s.tau2.is_finite() || !s.grand_mean.is_finite() {
            return Err(StoreError::Validation(format!(
                "non-finite surrogate scalar (tau2={}, grand_mean={}) for p={} metric={}",
                s.tau2, s.grand_mean, s.players, s.metric
            )));
        }
        if !s.beta_f32.len().is_multiple_of(4) {
            return Err(StoreError::Validation(format!(
                "misaligned beta_f32 blob ({} bytes) for p={} metric={}",
                s.beta_f32.len(),
                s.players,
                s.metric
            )));
        }
        for (i, chunk) in s.beta_f32.as_chunks::<4>().0.iter().enumerate() {
            let v = f32::from_le_bytes(*chunk);
            if !v.is_finite() {
                return Err(StoreError::Validation(format!(
                    "non-finite beta_f32[{i}]={v} for p={} metric={}",
                    s.players, s.metric
                )));
            }
        }
        if let Some(cov) = &s.cov_upper_f32 {
            if !cov.len().is_multiple_of(4) {
                return Err(StoreError::Validation(format!(
                    "misaligned cov_upper_f32 blob ({} bytes) for p={} metric={}",
                    cov.len(),
                    s.players,
                    s.metric
                )));
            }
            for (i, chunk) in cov.as_chunks::<4>().0.iter().enumerate() {
                let v = f32::from_le_bytes(*chunk);
                if !v.is_finite() {
                    return Err(StoreError::Validation(format!(
                        "non-finite cov_upper_f32[{i}]={v} for p={} metric={}",
                        s.players, s.metric
                    )));
                }
            }
        }
    }
    for tc in target_curves {
        let fields = [
            ("pm", tc.pm),
            ("se", tc.se),
            ("ci90_lo", tc.ci90_lo),
            ("ci90_hi", tc.ci90_hi),
            ("turns", tc.turns),
            ("p95", tc.p95),
            ("sd_pct", tc.sd_pct),
            ("skill", tc.skill),
            ("pacing", tc.pacing),
            ("arc", tc.arc),
            ("fairness", tc.fairness),
            ("loss_pct", tc.loss_pct),
            ("p_ok", tc.p_ok),
            ("bgg_delta", tc.bgg_delta),
            ("joint_p", tc.joint_p),
        ];
        for (name, val) in fields {
            if !val.is_finite() {
                return Err(StoreError::Validation(format!(
                    "non-finite {name}={val} in SqliteTargetCurveRow key={} p={} t={}",
                    tc.config_key, tc.players, tc.target
                )));
            }
        }
    }
    Ok(())
}
