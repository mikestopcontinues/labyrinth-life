//! Checkpoint, input/output, and vendor types for the resumable `benchmark-panel` harness.

use crate::provider::Decision2ExpandedEvaluation;
use crate::role_eval::SingleCriticEvaluation;
use lablife_core::Power;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const BENCHMARK_SCHEMA_VERSION: u32 = 1;
pub const BENCHMARK_RAW10_FORMULA: &str = "0.55 * labyrinthWit10 + 0.45 * deckFitAndAppeal10";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision2ExpCardResult {
    pub model: String,
    pub include_choices: bool,
    pub scored_at: String,
    pub elapsed_ms: u64,
    pub eval: Decision2ExpandedEvaluation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraCriticCardResult {
    pub model: String,
    pub provider: String,
    pub scored_at: String,
    pub elapsed_ms: u64,
    pub raw10: f64,
    pub eval: SingleCriticEvaluation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkCardEntry {
    pub id: String,
    pub role_key: String,
    pub powers: [Power; 2],
    pub flat_name: String,
    pub print_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision2_expanded: Option<Decision2ExpCardResult>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_critics: BTreeMap<String, ExtraCriticCardResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkCheckpoint {
    pub schema_version: u32,
    pub generated_at: String,
    pub updated_at: String,
    pub pool_path: String,
    pub pool_fnv1a64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision2_model: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_critic_vendors: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision2_exp_prompt_fnv1a64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critic_prompt_fnv1a64: Option<String>,
    pub raw10_formula: String,
    #[serde(default)]
    pub is_mock: bool,
    pub total_pool_cards: usize,
    #[serde(default)]
    pub failed_tasks: BTreeMap<String, String>,
    #[serde(default)]
    pub cards: BTreeMap<String, BenchmarkCardEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriticVendor {
    Gemini,
    OpenRouter,
    Xai,
    Anthropic,
}

impl CriticVendor {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::OpenRouter => "openrouter",
            Self::Xai => "xai",
            Self::Anthropic => "anthropic",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BenchmarkPanelInput {
    pub pool_path: PathBuf,
    pub out_path: PathBuf,
    pub limit: Option<usize>,
    pub concurrency: usize,
    pub run_decision2_exp: bool,
    pub decision2_model: String,
    pub include_choices: bool,
    pub extra_critics: Vec<(CriticVendor, String)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkPanelOutput {
    pub ok: bool,
    pub out_path: String,
    pub target_cards: usize,
    pub decision2_exp_completed: usize,
    pub extra_critic_completed: BTreeMap<String, usize>,
    pub newly_completed_calls: usize,
    pub failed_calls: usize,
    pub elapsed_ms: u64,
}
