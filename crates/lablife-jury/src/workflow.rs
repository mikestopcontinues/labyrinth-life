//! Reusable role-evaluation and queued role-brainstorming workflows, data-dir resolution,
//! audience artifact path management, and 4-critic panel construction.

use crate::clearance::{FormattedCustomRoleText, resolve_custom_role_formatting};
use crate::error::{JuryError, JuryResult};
use crate::provider::{
    AnthropicJudgeProvider, CliJudgeProvider, GeminiJudgeProvider, JudgeProvider, JudgeRequest,
    MockJudgeProvider,
};
use crate::role_eval::{
    All120Audit, EvaluatedWritersRoomOption, FiveModelPanelResult, QueuedGenRequest,
    QueuedGenStatus, RawWriterSeed, UpsertOptionMetadata, WritersRoomPayload,
    evaluate_single_role_with_providers, interleave_seeds_across_writers, upsert_evaluated_option,
    write_json_atomically,
};
use crate::role_prompts::{QueuedCardPromptSpec, build_queued_writer_pod_prompt};
use jiff::Timestamp;
use lablife_core::Power;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

const WRITER_POD_CHUNK_SIZE: usize = 5;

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
    pub fn resolve(wr_opt: Option<PathBuf>, mirror_opt: Option<PathBuf>, audit_opt: Option<PathBuf>) -> Self {
        let (drop_dir, repo_dir) = (resolve_default_data_dir().join("audience"), PathBuf::from("data/audience"));
        let (drop_wr, repo_wr) = (drop_dir.join("role-writers-room-32.json"), repo_dir.join("role-writers-room-32.json"));
        let primary_wr = wr_opt.unwrap_or_else(|| if drop_wr.exists() { drop_wr.clone() } else { repo_wr.clone() });
        let mirror_wr = mirror_opt.unwrap_or_else(|| if primary_wr == drop_wr { repo_wr } else { drop_wr });
        let (drop_audit, repo_audit) = (drop_dir.join("all-120-roles-deck-audit.json"), repo_dir.join("all-120-roles-deck-audit.json"));
        let audit_file = audit_opt.unwrap_or_else(|| if drop_audit.exists() { drop_audit } else { repo_audit });
        Self { primary_wr, mirror_wr, audit_file }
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
            let p: Arc<dyn JudgeProvider> =
                Arc::new(MockJudgeProvider::new(name, mock_critic_payload(note, wit, appeal)));
            (p, model.to_owned())
        };
        Self {
            grok: slot("mock-grok", "Mock grok note.", 8.1, 8.0, "grok-4.7"),
            fable: slot("mock-fable", "Mock fable note.", 8.4, 8.2, "claude-sonnet-4-5"),
            astra: slot("mock-astra", "Mock astra note.", 8.3, 8.1, "gemini-2.5-pro"),
            carbon: slot("mock-carbon", "Mock carbon note.", 8.0, 7.9, "gemini-2.5-flash"),
        }
    }

    pub fn from_env() -> JuryResult<Self> {
        let missing = |provider: &str, env_var: &str| JuryError::ProviderFailed {
            provider: provider.to_owned(),
            detail: format!("{env_var} is required for live role evaluation (or pass --mock-panel)"),
        };
        let anthropic = AnthropicJudgeProvider::from_env().map_err(|_| missing("anthropic", "ANTHROPIC_API_KEY"))?;
        let gemini: Arc<dyn JudgeProvider> =
            Arc::new(GeminiJudgeProvider::from_env().map_err(|_| missing("gemini", "GEMINI_API_KEY"))?);
        Ok(Self {
            grok: (Arc::new(CliJudgeProvider::new("grok", "grok", Vec::new())), "grok-4.7".to_owned()),
            fable: (Arc::new(anthropic), "claude-sonnet-4-5".to_owned()),
            astra: (Arc::clone(&gemini), "gemini-2.5-pro".to_owned()),
            carbon: (gemini, "gemini-2.5-flash".to_owned()),
        })
    }

    pub fn resolve(mock_panel: bool) -> JuryResult<Self> {
        if mock_panel { Ok(Self::mock()) } else { Self::from_env() }
    }

    pub async fn evaluate_single_role(&self, powers: [Power; 2], flat_name: &str) -> JuryResult<FiveModelPanelResult> {
        evaluate_single_role_with_providers(
            powers, flat_name,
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
pub async fn run_eval_role_workflow(input: &EvalRoleWorkflowInput) -> JuryResult<EvalRoleWorkflowOutput> {
    let started = Instant::now();
    let wr_payload: WritersRoomPayload = read_json_file(&input.paths.primary_wr)?;
    let all120_audit: All120Audit = read_json_file(&input.paths.audit_file)?;
    let audit_card = all120_audit.ranked120.iter().find(|r| r.id == input.card).ok_or_else(|| {
        JuryError::InvalidInput(format!("card `{}` not found in {}", input.card, input.paths.audit_file.display()))
    })?;

    let formatted = resolve_custom_role_formatting(&input.text)?;
    let panel = CriticPanelConfig::resolve(input.mock_panel)?
        .evaluate_single_role(audit_card.powers, &formatted.flat_name)
        .await?;
    let (updated_payload, saved_option, updated_card) = upsert_evaluated_option(
        &wr_payload, &all120_audit, &input.card, &formatted, &panel,
        all120_audit.pooled_model_calibration_stats, UpsertOptionMetadata::user_custom(),
    )?;
    if !input.dry_run {
        input.paths.write_with_optional_mirror(&updated_payload)?;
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

#[derive(Debug, Clone)]
pub struct GenRolesWorkflowInput {
    pub request: QueuedGenRequest,
    pub per_card_default: usize,
    pub status_path: Option<PathBuf>,
    pub paths: AudienceArtifactPaths,
    pub dry_run: bool,
    pub mock_panel: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenRolesWorkflowOutput {
    pub ok: bool,
    pub dry_run: bool,
    pub job_id: String,
    pub cards_updated: usize,
    pub ideas_added_total: usize,
    pub added_by_card: BTreeMap<String, usize>,
    pub elapsed_ms: u64,
}

/// Loads a `QueuedGenRequest` from a request JSON file or a comma-separated card ID list.
pub fn load_queued_gen_request(request_path: Option<&Path>, cards_csv: Option<&str>, per_card: usize) -> JuryResult<QueuedGenRequest> {
    if let Some(rp) = request_path {
        return read_json_file(rp);
    }
    let Some(csv) = cards_csv else {
        return Err(JuryError::InvalidInput("provide either --request <path> or --cards base-001,base-002".to_owned()));
    };
    let card_ids: Vec<String> = csv.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
    if card_ids.is_empty() {
        return Err(JuryError::InvalidInput("--cards must contain at least one card ID".to_owned()));
    }
    Ok(QueuedGenRequest {
        job_id: format!("cli-{}", Timestamp::now().as_millisecond()),
        card_ids, ideas_per_card: Some(per_card), active_flat_names_by_card: BTreeMap::new(),
    })
}

struct StatusReporter<'a> {
    path: Option<&'a Path>,
    req: &'a QueuedGenRequest,
    target_per_card: usize,
    started_iso: String,
    started: Instant,
}

#[derive(Clone, Copy)]
enum FinishState<'a> {
    Running,
    Succeeded(usize, &'a BTreeMap<String, usize>),
    Failed(&'a JuryError),
}

impl<'a> StatusReporter<'a> {
    fn new(path: Option<&'a Path>, req: &'a QueuedGenRequest, target_per_card: usize) -> Self {
        Self { path, req, target_per_card, started_iso: Timestamp::now().to_string(), started: Instant::now() }
    }

    fn emit(&self, state: &str, phase: &str, label: String, done: usize, total: usize, finish: FinishState<'_>) -> u64 {
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        let (finished_at, cards_updated, ideas_added_total, added_by_card, elapsed_opt, error) = match finish {
            FinishState::Running => (None, None, None, None, None, None),
            FinishState::Succeeded(added, by_card) => (
                Some(Timestamp::now().to_string()), Some(by_card.len()), Some(added),
                Some(by_card.clone()), Some(elapsed_ms), None,
            ),
            FinishState::Failed(err) => (
                Some(Timestamp::now().to_string()), None, None, None, Some(elapsed_ms), Some(err.to_string()),
            ),
        };
        if let Some(p) = self.path {
            let st = QueuedGenStatus {
                job_id: self.req.job_id.clone(), state: state.to_owned(), pid: Some(std::process::id()),
                started_at: self.started_iso.clone(), updated_at: Timestamp::now().to_string(), finished_at,
                card_ids: self.req.card_ids.clone(), ideas_per_card_target: self.target_per_card,
                phase: phase.to_owned(), phase_label: label, completed_units: done, total_units: total,
                cards_updated, ideas_added_total, added_by_card, elapsed_ms: elapsed_opt, error,
            };
            let _ = write_json_atomically(p, &st);
        }
        elapsed_ms
    }

    fn progress(&self, phase: &str, label: String, done: usize, total: usize) {
        self.emit("running", phase, label, done, total, FinishState::Running);
    }
}

/// Runs the queued writer-pod brainstorm + 5-model critic evaluation workflow with atomic status updates.
pub async fn run_gen_roles_workflow(input: &GenRolesWorkflowInput) -> JuryResult<GenRolesWorkflowOutput> {
    let target_per_card = input.request.ideas_per_card.unwrap_or(input.per_card_default).clamp(1, 12);
    let reporter = StatusReporter::new(input.status_path.as_deref(), &input.request, target_per_card);
    let res = run_gen_roles_inner(input, target_per_card, &reporter).await;
    if let Err(ref err) = res {
        reporter.emit("failed", "error", format!("Queued brainstorm failed: {err}"), 0, 1, FinishState::Failed(err));
    }
    res
}

async fn run_gen_roles_inner(
    input: &GenRolesWorkflowInput,
    target_per_card: usize,
    reporter: &StatusReporter<'_>,
) -> JuryResult<GenRolesWorkflowOutput> {
    let req = &input.request;
    reporter.progress("starting", format!("Preparing brainstorm for {} queued card(s)…", req.card_ids.len()), 0, req.card_ids.len().max(1) * 2);

    let mut wr_payload: WritersRoomPayload = read_json_file(&input.paths.primary_wr)?;
    let all120_audit: All120Audit = read_json_file(&input.paths.audit_file)?;
    let panel_cfg = CriticPanelConfig::resolve(input.mock_panel)?;

    let pod_specs: Vec<QueuedCardPromptSpec> = req.card_ids.iter().filter_map(|cid| {
        let row = all120_audit.ranked120.iter().find(|r| r.id == *cid)?;
        let existing = wr_payload.cards.iter().chain(wr_payload.prior_clinic_cards.iter())
            .find(|c| c.id == *cid)
            .map_or_default(|c| c.options.iter().map(|o| o.flat_name.clone()).collect());
        Some(QueuedCardPromptSpec {
            card_id: cid.clone(),
            powers: row.powers,
            current_active_flat_name: req.active_flat_names_by_card.get(cid).cloned().unwrap_or_else(|| row.flat_name.clone()),
            existing_option_flats: existing,
        })
    }).collect();

    let active_flats: Vec<String> = all120_audit.ranked120.iter().map(|r| r.flat_name.clone()).collect();
    let seeds = collect_writer_seeds(&pod_specs, &active_flats, target_per_card, input.mock_panel, &panel_cfg, reporter).await?;
    let ordered_seeds = interleave_seeds_across_writers(&seeds);

    let mut added_by_card: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_added = 0usize;
    let total_units = ordered_seeds.len().max(1);
    for (idx, seed) in ordered_seeds.iter().enumerate() {
        if added_by_card.get(&seed.card_id).copied().unwrap_or(0) >= target_per_card {
            continue;
        }
        let Some(audit_card) = all120_audit.ranked120.iter().find(|r| r.id == seed.card_id) else { continue };
        let Ok(formatted) = resolve_custom_role_formatting(&seed.raw_line) else { continue };
        reporter.progress("scoring", format!("Scoring idea {} / {} on {}…", idx + 1, total_units, seed.card_id), idx, total_units);
        let panel = panel_cfg.evaluate_single_role(audit_card.powers, &formatted.flat_name).await?;
        let mech = normalize_slot_mechanism(&seed.slot_tag);
        let meta = UpsertOptionMetadata { mechanism: &mech, author_model: &seed.writer, is_user_custom: false };
        let (next_wr, _, _) = upsert_evaluated_option(
            &wr_payload, &all120_audit, &seed.card_id, &formatted, &panel,
            all120_audit.pooled_model_calibration_stats, meta,
        )?;
        wr_payload = next_wr;
        *added_by_card.entry(seed.card_id.clone()).or_insert(0) += 1;
        total_added += 1;
    }

    if !input.dry_run {
        input.paths.write_with_optional_mirror(&wr_payload)?;
    }
    let elapsed_ms = reporter.emit(
        "succeeded", "done",
        format!("Added {total_added} new ideas across {} queued card(s).", added_by_card.len()),
        1, 1, FinishState::Succeeded(total_added, &added_by_card),
    );
    Ok(GenRolesWorkflowOutput {
        ok: true, dry_run: input.dry_run, job_id: req.job_id.clone(),
        cards_updated: added_by_card.len(), ideas_added_total: total_added, added_by_card, elapsed_ms,
    })
}

async fn collect_writer_seeds(
    pod_specs: &[QueuedCardPromptSpec],
    active_flats: &[String],
    target_per_card: usize,
    mock_panel: bool,
    panel_cfg: &CriticPanelConfig,
    reporter: &StatusReporter<'_>,
) -> JuryResult<Vec<RawWriterSeed>> {
    let mut seeds = Vec::new();
    if mock_panel {
        for spec in pod_specs {
            for k in 0..target_per_card {
                seeds.push(RawWriterSeed {
                    card_id: spec.card_id.clone(),
                    writer: if k % 2 == 0 { "fable-5.2" } else { "astra-6.3" }.to_owned(),
                    slot_tag: "COMPACT_BADGE".to_owned(),
                    raw_line: format!("a quiet {} inspector {}", spec.powers[0].id(), k + 1),
                });
            }
        }
        return Ok(seeds);
    }
    let total_chunks = pod_specs.len().div_ceil(WRITER_POD_CHUNK_SIZE).max(1);
    for (chunk_idx, chunk) in pod_specs.chunks(WRITER_POD_CHUNK_SIZE).enumerate() {
        let pod_label = format!("queued-pod-{}-of-{total_chunks}", chunk_idx + 1);
        let writer_prompt = build_queued_writer_pod_prompt(chunk, active_flats, &pod_label, target_per_card)?;
        reporter.progress(
            "brainstorming",
            format!("Brainstorming pod {} / {} ({} card(s))…", chunk_idx + 1, total_chunks, chunk.len()),
            chunk_idx,
            total_chunks,
        );
        let writer_req = JudgeRequest {
            model: panel_cfg.fable.1.clone(),
            system_prompt: "You are a Labyrinth Life role writer returning strict JSON.".to_owned(),
            user_prompt: writer_prompt, json_schema: None,
            max_tokens: ((chunk.len() * target_per_card * 140) as u32).clamp(2048, 8192), timeout_secs: 120,
        };
        let pitched = panel_cfg.fable.0.judge_json(&writer_req).await?;
        for item in pitched.get("pitches").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(cid), Some(line)) = (item.get("cardId").and_then(Value::as_str), item.get("rawLine").and_then(Value::as_str)) {
                seeds.push(RawWriterSeed {
                    card_id: cid.to_owned(), writer: "fable-5.2".to_owned(),
                    slot_tag: item.get("slotTag").and_then(Value::as_str).unwrap_or("COMPACT_BADGE").to_owned(),
                    raw_line: line.to_owned(),
                });
            }
        }
    }
    Ok(seeds)
}

fn read_json_file<T: DeserializeOwned>(path: &Path) -> JuryResult<T> {
    let raw = std::fs::read_to_string(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(serde_json::from_str(&raw)?)
}

fn normalize_slot_mechanism(slot_tag: &str) -> String {
    let norm = slot_tag.trim().to_ascii_lowercase();
    if norm.is_empty() { "compact_badge".to_owned() } else { norm }
}

fn mock_critic_payload(note: &str, wit: f64, appeal: f64) -> Value {
    json!({
        "note": note, "labyrinthWit10": wit, "deckFitAndAppeal10": appeal, "inhabitableAgency10": 8.6,
        "ontology": "human_vocational_aspirational", "worldLayer": "life_navigation_metaphor",
        "register": "deadpan_meta_restraint", "humanDomain": "commerce_hustle",
        "comedicDevice": "self_detonating_oxymoron"
    })
}
