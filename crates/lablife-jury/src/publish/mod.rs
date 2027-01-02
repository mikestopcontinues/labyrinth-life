//! Pure-Rust atomic publisher (`lablife-jury publish-audit`) writing Prompt-v2
//! `all-120-roles-deck-audit.json` and `human-2rater-ppi-calibration-study.json`
//! with explicit held-out 90 / card-pure 73 / all-120 / pilot-30 reporting and
//! rubric-anchor provenance flags.

mod audit;
mod ppi;

pub use audit::{AuditMethodology, AuditSummary, PublishedAuditDocument, PublishedAuditRow};
pub use ppi::{
    CategoryPpiShiftOut, PublishedPpiDocument, PublishedPpiSummary, PublishedRaterSummary,
};

use crate::calibration::HumanRoleRatingsStore;
use crate::error::{JuryError, JuryResult};
use crate::recalibrate::{RecalibratePanelReport, RecalibratePoolFile};
use crate::rescore::{Rescore120Checkpoint, load_rescore_targets_from_base_json};
use crate::role_eval::{
    ModelStatPair, PROMPT_V2_SCORING_WEIGHTS, PooledModelStats, write_json_atomically,
};
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const PUBLISHED_AUDIT_STUDY_ID: &str =
    "labyrinth-life-all-120-roles-prompt-v2-frontier-audit-v4";
pub const PUBLISHED_PPI_STUDY_ID: &str = "human-2rater-60-40-ppi-prompt-v2-loco-v1";
pub const PUBLISHED_PROMPT_COMMIT: &str = "9d4849f";

#[derive(Debug, Clone)]
pub struct PublishAuditInput {
    pub raw_path: PathBuf,
    pub report_path: PathBuf,
    pub ratings_path: PathBuf,
    pub pool_path: PathBuf,
    pub pilot_path: PathBuf,
    pub roles_path: PathBuf,
    pub existing_audit_path: Option<PathBuf>,
    pub existing_ppi_path: Option<PathBuf>,
    pub out_audit_path: PathBuf,
    pub out_ppi_path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishAuditOutput {
    pub ok: bool,
    pub out_audit_path: String,
    pub out_ppi_path: String,
    pub audit_study_id: String,
    pub ppi_study_id: String,
    pub total_canonical_cards: usize,
    pub rubric_anchor_count: usize,
    pub blind_evaluated_count: usize,
    pub top_classics_count: usize,
    pub solid_keepers_count: usize,
    pub borderline_polish_count: usize,
    pub consensus_iterate_count: usize,
    pub all120_loco_concordance_pct: Option<f64>,
    pub held_out90_loco_concordance_pct: Option<f64>,
    pub card_pure73_loco_concordance_pct: Option<f64>,
    pub pilot30_concordance_pct: Option<f64>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoringWeightsMap {
    pub grok: f64,
    pub fable: f64,
    pub astra: f64,
    pub carbon: f64,
    pub decision2: f64,
}

impl ScoringWeightsMap {
    #[must_use]
    pub const fn prompt_v2() -> Self {
        let (grok, fable, astra, carbon, decision2) = PROMPT_V2_SCORING_WEIGHTS;
        Self {
            grok,
            fable,
            astra,
            carbon,
            decision2,
        }
    }
}

pub(super) fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

pub(super) fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

pub(super) fn read_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> JuryResult<T> {
    let raw = std::fs::read_to_string(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(serde_json::from_str(&raw)?)
}

pub(super) fn compute_pooled_stats(values: &[[Option<f64>; 5]]) -> JuryResult<PooledModelStats> {
    let opt_stat_for = |idx: usize| -> Option<ModelStatPair> {
        let present: Vec<f64> = values.iter().filter_map(|r| r[idx]).collect();
        let n = present.len();
        if n == 0 {
            return None;
        }
        let nf = n as f64;
        let mean = present.iter().sum::<f64>() / nf;
        let sd = if n > 1 {
            let var = present.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (nf - 1.0);
            var.sqrt()
        } else {
            1.0
        };
        let sd_rounded = round4(sd);
        Some(ModelStatPair {
            mean10: round4(mean),
            sd10: if sd_rounded.is_finite() && sd_rounded > 1e-9 {
                sd_rounded
            } else {
                1.0
            },
        })
    };
    let req_stat_for = |idx: usize, judge: &str| -> JuryResult<ModelStatPair> {
        opt_stat_for(idx).ok_or_else(|| {
            JuryError::InvalidInput(format!(
                "cannot compute pooled calibration stats: required judge `{judge}` has 0 samples"
            ))
        })
    };
    Ok(PooledModelStats {
        grok: opt_stat_for(0),
        fable: req_stat_for(1, "fable")?,
        astra: req_stat_for(2, "astra")?,
        carbon: opt_stat_for(3),
        decision2: req_stat_for(4, "decision2")?,
    })
}

/// Builds and atomically publishes both `all-120-roles-deck-audit.json` and
/// `human-2rater-ppi-calibration-study.json` from the Prompt-v2 raw/report artifacts.
pub fn run_publish_audit(input: &PublishAuditInput) -> JuryResult<PublishAuditOutput> {
    let raw: Rescore120Checkpoint = read_json_file(&input.raw_path)?;
    if raw.is_mock {
        return Err(JuryError::InvalidInput(format!(
            "refusing to publish mock checkpoint `{}`",
            input.raw_path.display()
        )));
    }
    let report: RecalibratePanelReport = read_json_file(&input.report_path)?;
    let ratings: HumanRoleRatingsStore = read_json_file(&input.ratings_path)?;
    let pool: RecalibratePoolFile = read_json_file(&input.pool_path)?;
    let pilot: RecalibratePoolFile = read_json_file(&input.pilot_path)?;
    let (_, targets) = load_rescore_targets_from_base_json(&input.roles_path)?;
    let existing_audit: Option<Value> = match &input.existing_audit_path {
        Some(p) => Some(read_json_file(p)?),
        None => None,
    };
    let existing_ppi: Option<Value> = match &input.existing_ppi_path {
        Some(p) => Some(read_json_file(p)?),
        None => None,
    };

    let now = Timestamp::now().to_string();
    let audit_doc = audit::build_published_audit_document(
        &raw,
        &report,
        &pool,
        &targets,
        existing_audit.as_ref(),
        &now,
    )?;
    let ppi_doc = ppi::build_published_ppi_document(
        &report,
        &ratings,
        &pool,
        &pilot,
        existing_ppi.as_ref(),
        &now,
    );

    write_json_atomically(&input.out_audit_path, &audit_doc)?;
    write_json_atomically(&input.out_ppi_path, &ppi_doc)?;

    Ok(PublishAuditOutput {
        ok: true,
        out_audit_path: input.out_audit_path.display().to_string(),
        out_ppi_path: input.out_ppi_path.display().to_string(),
        audit_study_id: audit_doc.study_id,
        ppi_study_id: ppi_doc.study_id,
        total_canonical_cards: audit_doc.summary.total_cards,
        rubric_anchor_count: audit_doc.summary.rubric_anchor_count,
        blind_evaluated_count: audit_doc.summary.blind_evaluated_count,
        top_classics_count: audit_doc.summary.top_classics_count,
        solid_keepers_count: audit_doc.summary.solid_keepers_count,
        borderline_polish_count: audit_doc.summary.borderline_polish_count,
        consensus_iterate_count: audit_doc.summary.consensus_iterate_count,
        all120_loco_concordance_pct: ppi_doc.all120_loco_concordance_pct,
        held_out90_loco_concordance_pct: ppi_doc.held_out90_loco_concordance_pct,
        card_pure73_loco_concordance_pct: ppi_doc.card_pure73_loco_concordance_pct,
        pilot30_concordance_pct: ppi_doc.pilot30_concordance_pct,
    })
}
