//! Data-directory resolution, audience artifact path management, 4-critic panel construction,
//! and single-card custom role evaluation workflow.

use crate::clearance::{FormattedCustomRoleText, resolve_custom_role_formatting};
use crate::error::{JuryError, JuryResult};
use crate::provider::{
    AnthropicJudgeProvider, CliJudgeProvider, GeminiJudgeProvider, JudgeProvider, MockJudgeProvider,
};
use crate::role_eval::{
    All120Audit, EvaluatedWritersRoomOption, FiveModelPanelResult, UpsertOptionMetadata,
    WritersRoomPayload, evaluate_single_role_with_providers, upsert_evaluated_option_in_place,
    write_json_atomically,
};
use lablife_core::Power;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use super::read_json_file;

/// Resolves the canonical data directory from `LABLIFE_DATA_DIR`, `LLLAB_DATA_DIR`, or `$HOME/.local/share/lablife`.
#[must_use]
pub fn resolve_default_data_dir() -> PathBuf {
    for key in ["LABLIFE_DATA_DIR", "LLLAB_DATA_DIR"] {
        if let Ok(val) = std::env::var(key)
            && !val.trim().is_empty()
        {
            return PathBuf::from(val.trim());
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(home).join(".local/share/lablife")
}

/// Primary Writers' Room JSON path, optional mirror path, and canonical 120-card audit path.
#[derive(Debug, Clone)]
pub struct AudienceArtifactPaths {
    pub primary_wr: PathBuf,
    pub mirror_wr: PathBuf,
    pub audit_file: PathBuf,
}

impl AudienceArtifactPaths {
    #[must_use]
    pub fn resolve(
        wr_opt: Option<PathBuf>,
        mirror_opt: Option<PathBuf>,
        audit_opt: Option<PathBuf>,
    ) -> Self {
        let (drop_dir, repo_dir) = (
            resolve_default_data_dir().join("audience"),
            PathBuf::from("data/audience"),
        );
        let (drop_wr, repo_wr) = (
            drop_dir.join("role-writers-room-32.json"),
            repo_dir.join("role-writers-room-32.json"),
        );
        let primary_wr = wr_opt.unwrap_or_else(|| {
            if drop_wr.exists() {
                drop_wr.clone()
            } else {
                repo_wr.clone()
            }
        });
        let mirror_wr = mirror_opt.unwrap_or_else(|| {
            if primary_wr == drop_wr {
                repo_wr
            } else {
                drop_wr
            }
        });
        let (drop_audit, repo_audit) = (
            drop_dir.join("all-120-roles-deck-audit.json"),
            repo_dir.join("all-120-roles-deck-audit.json"),
        );
        let audit_file = audit_opt.unwrap_or_else(|| {
            if drop_audit.exists() {
                drop_audit
            } else {
                repo_audit
            }
        });
        Self {
            primary_wr,
            mirror_wr,
            audit_file,
        }
    }

    pub fn write_with_optional_mirror<T: Serialize>(&self, payload: &T) -> JuryResult<()> {
        write_json_atomically(&self.primary_wr, payload)?;
        if self.mirror_wr != self.primary_wr && self.mirror_wr.parent().is_some_and(Path::exists) {
            write_json_atomically(&self.mirror_wr, payload)?;
        }
        Ok(())
    }
}

/// 4-critic panel provider & model slot configuration, sharing one `GeminiJudgeProvider` across `astra` and `carbon`.
pub struct CriticPanelConfig {
    pub grok: (Arc<dyn JudgeProvider>, String),
    pub fable: (Arc<dyn JudgeProvider>, String),
    pub astra: (Arc<dyn JudgeProvider>, String),
    pub carbon: (Arc<dyn JudgeProvider>, String),
}

impl CriticPanelConfig {
    #[must_use]
    pub fn mock() -> Self {
        let slot = |name: &str, note: &str, wit: f64, appeal: f64, model: &str| {
            let p: Arc<dyn JudgeProvider> = Arc::new(MockJudgeProvider::new(
                name,
                mock_critic_payload(note, wit, appeal),
            ));
            (p, model.to_owned())
        };
        Self {
            grok: slot("mock-grok", "Mock grok note.", 8.1, 8.0, "grok-4.7"),
            fable: slot(
                "mock-fable",
                "Mock fable note.",
                8.4,
                8.2,
                "claude-sonnet-4-5",
            ),
            astra: slot("mock-astra", "Mock astra note.", 8.3, 8.1, "gemini-2.5-pro"),
            carbon: slot(
                "mock-carbon",
                "Mock carbon note.",
                8.0,
                7.9,
                "gemini-2.5-flash",
            ),
        }
    }

    pub fn from_env() -> JuryResult<Self> {
        let missing = |provider: &str, env_var: &str| JuryError::ProviderFailed {
            provider: provider.to_owned(),
            detail: format!(
                "{env_var} is required for live role evaluation (or pass --mock-panel)"
            ),
        };
        let anthropic = AnthropicJudgeProvider::from_env()
            .map_err(|_| missing("anthropic", "ANTHROPIC_API_KEY"))?;
        let gemini: Arc<dyn JudgeProvider> = Arc::new(
            GeminiJudgeProvider::from_env().map_err(|_| missing("gemini", "GEMINI_API_KEY"))?,
        );
        Ok(Self {
            grok: (
                Arc::new(CliJudgeProvider::new("grok", "grok", Vec::new())),
                "grok-4.7".to_owned(),
            ),
            fable: (Arc::new(anthropic), "claude-sonnet-4-5".to_owned()),
            astra: (Arc::clone(&gemini), "gemini-2.5-pro".to_owned()),
            carbon: (gemini, "gemini-2.5-flash".to_owned()),
        })
    }

    pub fn resolve(mock_panel: bool) -> JuryResult<Self> {
        if mock_panel {
            Ok(Self::mock())
        } else {
            Self::from_env()
        }
    }

    pub async fn evaluate_single_role(
        &self,
        powers: [Power; 2],
        flat_name: &str,
    ) -> JuryResult<FiveModelPanelResult> {
        evaluate_single_role_with_providers(
            powers,
            flat_name,
            (self.grok.0.as_ref(), self.grok.1.as_str()),
            (self.fable.0.as_ref(), self.fable.1.as_str()),
            (self.astra.0.as_ref(), self.astra.1.as_str()),
            (self.carbon.0.as_ref(), self.carbon.1.as_str()),
        )
        .await
    }
}

#[derive(Debug, Clone)]
pub struct EvalRoleWorkflowInput {
    pub card: String,
    pub text: String,
    pub paths: AudienceArtifactPaths,
    pub dry_run: bool,
    pub mock_panel: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalRoleWorkflowOutput {
    pub ok: bool,
    pub dry_run: bool,
    pub card_id: String,
    pub elapsed_ms: u64,
    pub formatted: FormattedCustomRoleText,
    pub saved_option: EvaluatedWritersRoomOption,
    pub option_count_on_card: usize,
}

/// Evaluates custom role copy on one card across the critic panel and upserts into Writers' Room.
pub async fn run_eval_role_workflow(
    input: &EvalRoleWorkflowInput,
) -> JuryResult<EvalRoleWorkflowOutput> {
    let started = Instant::now();
    let mut wr_payload: WritersRoomPayload = read_json_file(&input.paths.primary_wr)?;
    let all120_audit: All120Audit = read_json_file(&input.paths.audit_file)?;
    let audit_card = all120_audit
        .ranked120
        .iter()
        .find(|r| r.id == input.card)
        .ok_or_else(|| {
            JuryError::InvalidInput(format!(
                "card `{}` not found in {}",
                input.card,
                input.paths.audit_file.display()
            ))
        })?;

    let formatted = resolve_custom_role_formatting(&input.text)?;
    let panel = CriticPanelConfig::resolve(input.mock_panel)?
        .evaluate_single_role(audit_card.powers, &formatted.flat_name)
        .await?;
    let (saved_option, updated_card) = upsert_evaluated_option_in_place(
        &mut wr_payload,
        &all120_audit,
        &input.card,
        &formatted,
        &panel,
        all120_audit.pooled_model_calibration_stats,
        UpsertOptionMetadata::user_custom(),
    )?;
    if !input.dry_run {
        input.paths.write_with_optional_mirror(&wr_payload)?;
    }

    Ok(EvalRoleWorkflowOutput {
        ok: true,
        dry_run: input.dry_run,
        card_id: input.card.clone(),
        elapsed_ms: started.elapsed().as_millis() as u64,
        formatted,
        saved_option,
        option_count_on_card: updated_card.options.len(),
    })
}

fn mock_critic_payload(note: &str, wit: f64, appeal: f64) -> Value {
    json!({
        "note": note, "labyrinthWit10": wit, "deckFitAndAppeal10": appeal, "inhabitableAgency10": 8.6,
        "ontology": "human_vocational_aspirational", "worldLayer": "life_navigation_metaphor",
        "register": "deadpan_meta_restraint", "humanDomain": "commerce_hustle",
        "comedicDevice": "self_detonating_oxymoron"
    })
}
