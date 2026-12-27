//! `sqlx` SQLite WAL store for experiment sweeps (`meta`, `runs`, `configs`,
//! `surrogate_models` with packed `f32` BLOBs, and `target_curves`).

mod reader;
mod writer;

pub use reader::{LoadedSurrogateModel, SweepSqliteReader, open_sqlite_read_only};
pub use writer::SweepSqliteWriter;

use anyhow::Result;
use lablife_core::{FNV1A_64_OFFSET, fnv1a_64_mix as fnv_mix_u64};

#[derive(Debug, Clone)]
pub struct SqliteConfigRow {
    pub key: String,
    pub id: String,
    pub label: String,
    pub board: String,
    pub turn_order: String,
    pub hazards: String,
    pub void_rule: String,
    pub hazard_move: String,
    pub luck: String,
    pub sanctuary_slot: String,
    pub sanctuary_mode: String,
    pub know_how_override: String,
    pub command: String,
    pub deck_exhaustion: String,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishSummary {
    pub seq: i64,
    pub dirty_configs: usize,
    pub dirty_curves: usize,
}

#[inline]
fn fnv_mix_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    h = fnv_mix_u64(h, bytes.len() as u64);
    for &b in bytes {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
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

/// Validates that every float bound to SQLite (`configs`, `surrogate_models`, `target_curves`)
/// is finite (no `NaN` or `±Inf`) BEFORE opening the write transaction.
pub(super) fn validate_snapshot_finite(
    configs: &[SqliteConfigRow],
    surrogates: &[SqliteSurrogateRow],
    target_curves: &[SqliteTargetCurveRow],
) -> Result<()> {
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
                anyhow::bail!("non-finite {name}={val} in SqliteConfigRow key={}", c.key);
            }
        }
    }
    for s in surrogates {
        if !s.tau2.is_finite() || !s.grand_mean.is_finite() {
            anyhow::bail!(
                "non-finite surrogate scalar (tau2={}, grand_mean={}) for p={} metric={}",
                s.tau2,
                s.grand_mean,
                s.players,
                s.metric
            );
        }
        if s.beta_f32.len() % 4 != 0 {
            anyhow::bail!(
                "misaligned beta_f32 blob ({} bytes) for p={} metric={}",
                s.beta_f32.len(),
                s.players,
                s.metric
            );
        }
        for (i, chunk) in s.beta_f32.as_chunks::<4>().0.iter().enumerate() {
            let v = f32::from_le_bytes(*chunk);
            if !v.is_finite() {
                anyhow::bail!(
                    "non-finite beta_f32[{i}]={v} for p={} metric={}",
                    s.players,
                    s.metric
                );
            }
        }
        if let Some(cov) = &s.cov_upper_f32 {
            if cov.len() % 4 != 0 {
                anyhow::bail!(
                    "misaligned cov_upper_f32 blob ({} bytes) for p={} metric={}",
                    cov.len(),
                    s.players,
                    s.metric
                );
            }
            for (i, chunk) in cov.as_chunks::<4>().0.iter().enumerate() {
                let v = f32::from_le_bytes(*chunk);
                if !v.is_finite() {
                    anyhow::bail!(
                        "non-finite cov_upper_f32[{i}]={v} for p={} metric={}",
                        s.players,
                        s.metric
                    );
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
                anyhow::bail!(
                    "non-finite {name}={val} in SqliteTargetCurveRow key={} p={} t={}",
                    tc.config_key,
                    tc.players,
                    tc.target
                );
            }
        }
    }
    Ok(())
}
