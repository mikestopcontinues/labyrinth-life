//! Data transfer types and calibrated pooled-model normalization tables for role evaluation.

use crate::linguistics::{
    RoleComedicDevice, RoleHumanDomain, RoleOntology, RoleRegister, RoleSyntacticFrame,
    RoleWorldLayer,
};
use crate::provider::{
    DEFAULT_ASTRA_MODEL, DEFAULT_CARBON_MODEL, DEFAULT_DECISION2_MODEL, DEFAULT_FABLE_MODEL,
    DEFAULT_GROK_MODEL,
};
use lablife_core::Power;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatPair {
    pub mean10: f64,
    pub sd10: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PooledModelStats {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grok: Option<ModelStatPair>,
    pub fable: ModelStatPair,
    pub astra: ModelStatPair,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carbon: Option<ModelStatPair>,
    pub decision2: ModelStatPair,
}

/// Unified 191-card Prompt-v2 normalization table (`grok-4.7`, `claude-fable-5-2`,
/// `openai/gpt-6.3-astra`, `gemini-4-helium`, `gemini-decision-2`), eliminating the legacy
/// Prompt-v1 canonical-vs-AI stratum split.
pub const UNIFIED_191_PROMPT_V2_STATS: PooledModelStats = PooledModelStats {
    grok: Some(ModelStatPair {
        mean10: 6.0564,
        sd10: 1.9483,
    }),
    fable: ModelStatPair {
        mean10: 6.1189,
        sd10: 1.5949,
    },
    astra: ModelStatPair {
        mean10: 6.0716,
        sd10: 1.9874,
    },
    carbon: Some(ModelStatPair {
        mean10: 5.7147,
        sd10: 1.9489,
    }),
    decision2: ModelStatPair {
        mean10: 5.8906,
        sd10: 1.5000,
    },
};

/// Unified `lambda = 0.25` 3-family frontier diversification simplex weights:
/// `(grok, fable, astra, carbon/helium, decision2)` summing to `1.0`.
pub const PROMPT_V2_SCORING_WEIGHTS: (f64, f64, f64, f64, f64) = (0.0, 0.357, 0.125, 0.0, 0.518);

/// The 6 non-pool canonical `base.json` cards used as positive voice anchors in Prompt-v2.
pub const PROMPT_V2_RUBRIC_ANCHOR_CARD_IDS: [&str; 6] = [
    "base-070", "base-106", "base-050", "base-039", "base-014", "base-074",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleCriticEvaluation {
    pub note: String,
    pub labyrinth_wit10: f64,
    pub deck_fit_and_appeal10: f64,
    pub inhabitable_agency10: f64,
    pub ontology: RoleOntology,
    pub world_layer: RoleWorldLayer,
    pub register: RoleRegister,
    pub human_domain: RoleHumanDomain,
    pub comedic_device: RoleComedicDevice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelModelIds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grok: Option<String>,
    pub fable: String,
    pub astra: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carbon: Option<String>,
    pub decision2: String,
}

impl PanelModelIds {
    /// Active 3-model live panel (`claude-fable-5-2`, `openai/gpt-6.3-astra`, `gemini-decision-2`).
    #[must_use]
    pub fn frontier() -> Self {
        Self {
            grok: None,
            fable: DEFAULT_FABLE_MODEL.to_owned(),
            astra: DEFAULT_ASTRA_MODEL.to_owned(),
            carbon: None,
            decision2: DEFAULT_DECISION2_MODEL.to_owned(),
        }
    }

    /// Legacy 5-model v3 panel IDs (`grok-4.7` + `gemini-4-helium` retained for replay/tests).
    #[must_use]
    pub fn legacy_five() -> Self {
        Self {
            grok: Some(DEFAULT_GROK_MODEL.to_owned()),
            fable: DEFAULT_FABLE_MODEL.to_owned(),
            astra: DEFAULT_ASTRA_MODEL.to_owned(),
            carbon: Some(DEFAULT_CARBON_MODEL.to_owned()),
            decision2: DEFAULT_DECISION2_MODEL.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision2SingleEvaluation {
    pub voice1_to5: f64,
    pub agency1_to5: f64,
    pub score10_equiv: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_probabilities: Option<BTreeMap<String, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agency_probabilities: Option<BTreeMap<String, f64>>,
}

/// Critic panel evaluation payload. Active live scoring populates `fable`, `astra`, and
/// `decision2` (with `grok` and `carbon` set to `None` / omitted in JSON); legacy 5-model
/// checkpoints deserialize cleanly with `Some(...)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiveModelPanelResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grok: Option<SingleCriticEvaluation>,
    pub fable: SingleCriticEvaluation,
    pub astra: SingleCriticEvaluation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carbon: Option<SingleCriticEvaluation>,
    pub decision2: Decision2SingleEvaluation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_models: Option<PanelModelIds>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawModelScores10 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grok: Option<f64>,
    pub fable: f64,
    pub astra: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carbon: Option<f64>,
    pub decision2: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CriticNotes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grok: Option<String>,
    #[serde(default)]
    pub fable: String,
    #[serde(default)]
    pub astra: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carbon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct EvaluatedWritersRoomOption {
    pub option_number: u32,
    pub is_original: bool,
    #[serde(default)]
    pub is_coordinate_ascent_optimal: bool,
    #[serde(default)]
    pub is_prior_suggestion: bool,
    #[serde(default)]
    pub is_user_custom: bool,
    #[serde(default)]
    pub mechanism: String,
    #[serde(default)]
    pub author_model: String,
    pub flat_name: String,
    pub print_name: String,
    #[serde(default)]
    pub min_clearance_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ontology: Option<RoleOntology>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub world_layer: Option<RoleWorldLayer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub register: Option<RoleRegister>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub human_domain: Option<RoleHumanDomain>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comedic_device: Option<RoleComedicDevice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub syntactic_frame: Option<RoleSyntacticFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inhabitable_agency10: Option<f64>,
    #[serde(default)]
    pub composite100: f64,
    #[serde(default)]
    pub delta_vs_original100: f64,
    #[serde(default)]
    pub mean_punch10: f64,
    #[serde(default)]
    pub mean_appeal10: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw10: Option<RawModelScores10>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<CriticNotes>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub punch_note: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritersRoomCardEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deck_rank: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_deck_composite100: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_new_composite100: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best_delta_vs_original100: Option<f64>,
    pub options: Vec<EvaluatedWritersRoomOption>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prior_options: Vec<EvaluatedWritersRoomOption>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritersRoomPayload {
    pub study_id: String,
    pub cards: Vec<WritersRoomCardEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prior_clinic_cards: Vec<WritersRoomCardEntry>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct All120AuditRow {
    pub id: String,
    pub deck_rank: u32,
    pub powers: [Power; 2],
    pub flat_name: String,
    pub print_name: String,
    pub tier: String,
    pub min_clearance_mm: f64,
    pub iterate_votes_out_of4: u32,
    pub deck_composite100: f64,
    pub mean_punch10: f64,
    pub mean_appeal10: f64,
    pub raw10: RawModelScores10,
    pub notes: CriticNotes,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct All120Audit {
    pub ranked120: Vec<All120AuditRow>,
    #[serde(default)]
    pub pooled_model_calibration_stats: Option<PooledModelStats>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedGenRequest {
    pub job_id: String,
    pub card_ids: Vec<String>,
    #[serde(default)]
    pub ideas_per_card: Option<usize>,
    #[serde(default)]
    pub active_flat_names_by_card: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedGenStatus {
    pub job_id: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    pub started_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    pub card_ids: Vec<String>,
    pub ideas_per_card_target: usize,
    pub phase: String,
    pub phase_label: String,
    pub completed_units: usize,
    pub total_units: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards_updated: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ideas_added_total: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_by_card: Option<BTreeMap<String, usize>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawWriterSeed {
    pub card_id: String,
    pub writer: String,
    pub slot_tag: String,
    pub raw_line: String,
}
