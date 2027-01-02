//! Reusable role-evaluation and queued role-brainstorming workflows, data-dir resolution,
//! audience artifact path management, and active 3-model frontier critic panel construction.

mod panel;

pub use panel::{
    AudienceArtifactPaths, CriticPanelConfig, EvalRoleWorkflowInput, EvalRoleWorkflowOutput,
    resolve_default_data_dir, run_eval_role_workflow,
};

use crate::clearance::{FormattedCustomRoleText, resolve_custom_role_formatting};
use crate::error::{JuryError, JuryResult};
use crate::provider::JudgeRequest;
use crate::role_eval::{
    All120Audit, FiveModelPanelResult, QueuedGenRequest, QueuedGenStatus, RawWriterSeed,
    UpsertOptionMetadata, WritersRoomPayload, interleave_seeds_across_writers,
    upsert_evaluated_option_in_place, write_json_atomically,
};
use crate::role_prompts::{QueuedCardPromptSpec, build_queued_writer_pod_prompt};
use jiff::Timestamp;
use lablife_core::Power;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const WRITER_POD_CHUNK_SIZE: usize = 3;
const WRITER_POD_CONCURRENCY: usize = 4;
const SEED_SCORING_CONCURRENCY: usize = 6;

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
pub fn load_queued_gen_request(
    request_path: Option<&Path>,
    cards_csv: Option<&str>,
    per_card: usize,
) -> JuryResult<QueuedGenRequest> {
    if let Some(rp) = request_path {
        return read_json_file(rp);
    }
    let Some(csv) = cards_csv else {
        return Err(JuryError::InvalidInput(
            "provide either --request <path> or --cards base-001,base-002".to_owned(),
        ));
    };
    let card_ids: Vec<String> = csv
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if card_ids.is_empty() {
        return Err(JuryError::InvalidInput(
            "--cards must contain at least one card ID".to_owned(),
        ));
    }
    Ok(QueuedGenRequest {
        job_id: format!("cli-{}", Timestamp::now().as_millisecond()),
        card_ids,
        ideas_per_card: Some(per_card),
        active_flat_names_by_card: BTreeMap::new(),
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
        Self {
            path,
            req,
            target_per_card,
            started_iso: Timestamp::now().to_string(),
            started: Instant::now(),
        }
    }

    fn emit(
        &self,
        state: &str,
        phase: &str,
        label: String,
        done: usize,
        total: usize,
        finish: FinishState<'_>,
    ) -> u64 {
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        let (finished_at, cards_updated, ideas_added_total, added_by_card, elapsed_opt, error) =
            match finish {
                FinishState::Running => (None, None, None, None, None, None),
                FinishState::Succeeded(added, by_card) => (
                    Some(Timestamp::now().to_string()),
                    Some(by_card.len()),
                    Some(added),
                    Some(by_card.clone()),
                    Some(elapsed_ms),
                    None,
                ),
                FinishState::Failed(err) => (
                    Some(Timestamp::now().to_string()),
                    None,
                    None,
                    None,
                    Some(elapsed_ms),
                    Some(err.to_string()),
                ),
            };
        if let Some(p) = self.path {
            let st = QueuedGenStatus {
                job_id: self.req.job_id.clone(),
                state: state.to_owned(),
                pid: Some(std::process::id()),
                started_at: self.started_iso.clone(),
                updated_at: Timestamp::now().to_string(),
                finished_at,
                card_ids: self.req.card_ids.clone(),
                ideas_per_card_target: self.target_per_card,
                phase: phase.to_owned(),
                phase_label: label,
                completed_units: done,
                total_units: total,
                cards_updated,
                ideas_added_total,
                added_by_card,
                elapsed_ms: elapsed_opt,
                error,
            };
            let _ = write_json_atomically(p, &st);
        }
        elapsed_ms
    }

    fn progress(&self, phase: &str, label: String, done: usize, total: usize) {
        self.emit("running", phase, label, done, total, FinishState::Running);
    }
}

struct PlannedSeedWork {
    order_idx: usize,
    seed: RawWriterSeed,
    powers: [Power; 2],
    formatted: FormattedCustomRoleText,
}

/// Runs the queued writer-pod brainstorm + active 3-model critic evaluation workflow with atomic status updates.
pub async fn run_gen_roles_workflow(
    input: &GenRolesWorkflowInput,
) -> JuryResult<GenRolesWorkflowOutput> {
    let target_per_card = input
        .request
        .ideas_per_card
        .unwrap_or(input.per_card_default)
        .clamp(1, 12);
    let reporter = StatusReporter::new(
        input.status_path.as_deref(),
        &input.request,
        target_per_card,
    );
    let panel_cfg = match CriticPanelConfig::resolve(input.mock_panel) {
        Ok(cfg) => Arc::new(cfg),
        Err(err) => {
            reporter.emit(
                "failed",
                "error",
                format!("Queued brainstorm failed: {err}"),
                0,
                1,
                FinishState::Failed(&err),
            );
            return Err(err);
        }
    };
    let res = run_gen_roles_inner(input, target_per_card, &panel_cfg, &reporter).await;
    if let Err(ref err) = res {
        reporter.emit(
            "failed",
            "error",
            format!("Queued brainstorm failed: {err}"),
            0,
            1,
            FinishState::Failed(err),
        );
    }
    res
}

/// Runs the queued writer-pod brainstorm + active 3-model critic evaluation workflow with an injected
/// [`CriticPanelConfig`] (enabling custom or delayed `JudgeProvider` test doubles without env vars).
pub async fn run_gen_roles_workflow_with_panel(
    input: &GenRolesWorkflowInput,
    panel_cfg: Arc<CriticPanelConfig>,
) -> JuryResult<GenRolesWorkflowOutput> {
    let target_per_card = input
        .request
        .ideas_per_card
        .unwrap_or(input.per_card_default)
        .clamp(1, 12);
    let reporter = StatusReporter::new(
        input.status_path.as_deref(),
        &input.request,
        target_per_card,
    );
    let res = run_gen_roles_inner(input, target_per_card, &panel_cfg, &reporter).await;
    if let Err(ref err) = res {
        reporter.emit(
            "failed",
            "error",
            format!("Queued brainstorm failed: {err}"),
            0,
            1,
            FinishState::Failed(err),
        );
    }
    res
}

async fn run_gen_roles_inner(
    input: &GenRolesWorkflowInput,
    target_per_card: usize,
    panel_cfg: &Arc<CriticPanelConfig>,
    reporter: &StatusReporter<'_>,
) -> JuryResult<GenRolesWorkflowOutput> {
    let req = &input.request;
    reporter.progress(
        "starting",
        format!(
            "Preparing brainstorm for {} queued card(s)…",
            req.card_ids.len()
        ),
        0,
        req.card_ids.len().max(1) * 2,
    );

    let mut wr_payload: WritersRoomPayload = read_json_file(&input.paths.primary_wr)?;
    let all120_audit: All120Audit = read_json_file(&input.paths.audit_file)?;

    let pod_specs: Vec<QueuedCardPromptSpec> = req
        .card_ids
        .iter()
        .filter_map(|cid| {
            let row = all120_audit.ranked120.iter().find(|r| r.id == *cid)?;
            let existing = wr_payload
                .cards
                .iter()
                .chain(wr_payload.prior_clinic_cards.iter())
                .find(|c| c.id == *cid)
                .map_or_default(|c| {
                    c.options
                        .iter()
                        .chain(c.prior_options.iter())
                        .map(|o| o.flat_name.clone())
                        .collect()
                });
            Some(QueuedCardPromptSpec {
                card_id: cid.clone(),
                powers: row.powers,
                current_active_flat_name: req
                    .active_flat_names_by_card
                    .get(cid)
                    .cloned()
                    .unwrap_or_else(|| row.flat_name.clone()),
                existing_option_flats: existing,
            })
        })
        .collect();

    let active_flats: Vec<String> = all120_audit
        .ranked120
        .iter()
        .map(|r| r.flat_name.clone())
        .collect();
    let seeds = collect_writer_seeds(
        &pod_specs,
        &active_flats,
        target_per_card,
        input.mock_panel,
        panel_cfg,
        reporter,
    )
    .await?;
    let ordered_seeds = interleave_seeds_across_writers(&seeds);

    let allowed_card_ids: HashSet<&str> = pod_specs.iter().map(|s| s.card_id.as_str()).collect();
    let mut seen_norm_by_card: HashMap<String, HashSet<String>> =
        HashMap::with_capacity(pod_specs.len());
    for spec in &pod_specs {
        let entry = seen_norm_by_card.entry(spec.card_id.clone()).or_default();
        entry.insert(spec.current_active_flat_name.trim().to_lowercase());
        for existing in &spec.existing_option_flats {
            entry.insert(existing.trim().to_lowercase());
        }
    }
    let mut planned_by_card: BTreeMap<String, usize> = BTreeMap::new();
    let mut work_items: Vec<PlannedSeedWork> = Vec::new();
    for seed in ordered_seeds {
        if !allowed_card_ids.contains(seed.card_id.as_str()) {
            continue;
        }
        let planned = planned_by_card.entry(seed.card_id.clone()).or_insert(0);
        if *planned >= target_per_card {
            continue;
        }
        let Some(audit_card) = all120_audit.ranked120.iter().find(|r| r.id == seed.card_id) else {
            continue;
        };
        let Ok(formatted) = resolve_custom_role_formatting(&seed.raw_line) else {
            continue;
        };
        let norm_flat = formatted.flat_name.trim().to_lowercase();
        if !seen_norm_by_card
            .entry(seed.card_id.clone())
            .or_default()
            .insert(norm_flat)
        {
            continue;
        }
        *planned += 1;
        let order_idx = work_items.len();
        work_items.push(PlannedSeedWork {
            order_idx,
            seed,
            powers: audit_card.powers,
            formatted,
        });
    }

    let total_units = work_items.len().max(1);
    if !work_items.is_empty() {
        reporter.progress(
            "scoring",
            format!("Scoring 0 / {} ideas…", work_items.len()),
            0,
            total_units,
        );
    }

    let sem = Arc::new(Semaphore::new(SEED_SCORING_CONCURRENCY));
    let mut join_set: JoinSet<JuryResult<(PlannedSeedWork, FiveModelPanelResult)>> = JoinSet::new();
    for item in work_items {
        let sem = Arc::clone(&sem);
        let panel_cfg = Arc::clone(panel_cfg);
        join_set.spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|_| JuryError::ProviderFailed {
                    provider: "seed-scorer".to_owned(),
                    detail: "concurrency semaphore closed".to_owned(),
                })?;
            let panel = panel_cfg
                .evaluate_single_role(item.powers, &item.formatted.flat_name)
                .await?;
            Ok((item, panel))
        });
    }

    let mut pending_apply: BTreeMap<usize, (PlannedSeedWork, FiveModelPanelResult)> =
        BTreeMap::new();
    let mut next_apply_idx = 0usize;
    let mut completed_count = 0usize;
    let mut added_by_card: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_added = 0usize;

    while let Some(res) = join_set.join_next().await {
        let (item, panel) = match res {
            Ok(Ok(pair)) => pair,
            Ok(Err(err)) => {
                join_set.abort_all();
                return Err(err);
            }
            Err(join_err) => {
                join_set.abort_all();
                return Err(JuryError::ProviderFailed {
                    provider: "seed-scorer".to_owned(),
                    detail: format!("scoring task failed: {join_err}"),
                });
            }
        };
        completed_count += 1;
        reporter.progress(
            "scoring",
            format!(
                "Scored idea {completed_count} / {total_units} ({})…",
                item.seed.card_id
            ),
            completed_count,
            total_units,
        );
        pending_apply.insert(item.order_idx, (item, panel));

        // Apply ready evaluations in strict deterministic seed order via zero-clone in-place upsert.
        while let Some((ready_item, ready_panel)) = pending_apply.remove(&next_apply_idx) {
            let mech = normalize_slot_mechanism(&ready_item.seed.slot_tag);
            let meta = UpsertOptionMetadata {
                mechanism: &mech,
                author_model: &ready_item.seed.writer,
                is_user_custom: false,
            };
            let prev_opt_count = wr_payload
                .cards
                .iter()
                .chain(wr_payload.prior_clinic_cards.iter())
                .find(|c| c.id == ready_item.seed.card_id)
                .map_or(0, |c| c.options.len() + c.prior_options.len());
            let updated_card = match upsert_evaluated_option_in_place(
                &mut wr_payload,
                &all120_audit,
                &ready_item.seed.card_id,
                &ready_item.formatted,
                &ready_panel,
                all120_audit.pooled_model_calibration_stats,
                meta,
            ) {
                Ok((_, card)) => card,
                Err(err) => {
                    join_set.abort_all();
                    return Err(err);
                }
            };
            if updated_card.options.len() + updated_card.prior_options.len() > prev_opt_count {
                *added_by_card.entry(ready_item.seed.card_id).or_insert(0) += 1;
                total_added += 1;
            }
            next_apply_idx += 1;
        }
    }

    if !input.dry_run {
        input.paths.write_with_optional_mirror(&wr_payload)?;
    }
    let elapsed_ms = reporter.emit(
        "succeeded",
        "done",
        format!(
            "Added {total_added} new ideas across {} queued card(s).",
            added_by_card.len()
        ),
        1,
        1,
        FinishState::Succeeded(total_added, &added_by_card),
    );
    Ok(GenRolesWorkflowOutput {
        ok: true,
        dry_run: input.dry_run,
        job_id: req.job_id.clone(),
        cards_updated: added_by_card.len(),
        ideas_added_total: total_added,
        added_by_card,
        elapsed_ms,
    })
}

async fn collect_writer_seeds(
    pod_specs: &[QueuedCardPromptSpec],
    active_flats: &[String],
    target_per_card: usize,
    mock_panel: bool,
    panel_cfg: &Arc<CriticPanelConfig>,
    reporter: &StatusReporter<'_>,
) -> JuryResult<Vec<RawWriterSeed>> {
    if mock_panel {
        let mut seeds = Vec::with_capacity(pod_specs.len() * target_per_card);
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

    let chunks: Vec<&[QueuedCardPromptSpec]> = pod_specs.chunks(WRITER_POD_CHUNK_SIZE).collect();
    if chunks.is_empty() {
        return Ok(Vec::new());
    }
    let total_chunks = chunks.len();
    let mut chunk_requests: Vec<(usize, HashSet<String>, JudgeRequest)> =
        Vec::with_capacity(total_chunks);
    for (chunk_idx, chunk) in chunks.iter().enumerate() {
        let pod_label = format!("queued-pod-{}-of-{total_chunks}", chunk_idx + 1);
        let writer_prompt =
            build_queued_writer_pod_prompt(chunk, active_flats, &pod_label, target_per_card)?;
        let chunk_allowed: HashSet<String> = chunk.iter().map(|s| s.card_id.clone()).collect();
        chunk_requests.push((
            chunk_idx,
            chunk_allowed,
            JudgeRequest {
                model: panel_cfg.fable.1.clone(),
                system_prompt: "You are a Labyrinth Life role writer returning strict JSON."
                    .to_owned(),
                user_prompt: writer_prompt,
                json_schema: None,
                max_tokens: ((chunk.len() * target_per_card * 320) as u32).clamp(8192, 16_384),
                timeout_secs: 180,
            },
        ));
    }

    reporter.progress(
        "brainstorming",
        format!(
            "Brainstorming 0 / {total_chunks} pod(s) ({} card(s))…",
            pod_specs.len()
        ),
        0,
        total_chunks,
    );

    let sem = Arc::new(Semaphore::new(WRITER_POD_CONCURRENCY));
    let mut join_set: JoinSet<JuryResult<(usize, Vec<RawWriterSeed>)>> = JoinSet::new();
    for (chunk_idx, chunk_allowed, writer_req) in chunk_requests {
        let sem = Arc::clone(&sem);
        let fable = Arc::clone(&panel_cfg.fable.0);
        join_set.spawn(async move {
            let _permit = sem
                .acquire_owned()
                .await
                .map_err(|_| JuryError::ProviderFailed {
                    provider: "writer-pod".to_owned(),
                    detail: "concurrency semaphore closed".to_owned(),
                })?;
            let pitched = fable.judge_json(&writer_req).await?;
            let Some(pitches) = pitched.get("pitches").and_then(Value::as_array) else {
                return Err(JuryError::ProviderFailed {
                    provider: "writer-pod".to_owned(),
                    detail: "writer response JSON missing required `pitches` array".to_owned(),
                });
            };
            let mut chunk_seeds = Vec::with_capacity(pitches.len());
            for item in pitches {
                if let (Some(cid), Some(line)) = (
                    item.get("cardId").and_then(Value::as_str),
                    item.get("rawLine").and_then(Value::as_str),
                ) && chunk_allowed.contains(cid)
                {
                    chunk_seeds.push(RawWriterSeed {
                        card_id: cid.to_owned(),
                        writer: "fable-5.2".to_owned(),
                        slot_tag: item
                            .get("slotTag")
                            .and_then(Value::as_str)
                            .unwrap_or("COMPACT_BADGE")
                            .to_owned(),
                        raw_line: line.to_owned(),
                    });
                }
            }
            Ok((chunk_idx, chunk_seeds))
        });
    }

    let mut seeds_by_chunk: BTreeMap<usize, Vec<RawWriterSeed>> = BTreeMap::new();
    let mut done_chunks = 0usize;
    while let Some(res) = join_set.join_next().await {
        let (chunk_idx, chunk_seeds) = match res {
            Ok(Ok(pair)) => pair,
            Ok(Err(err)) => {
                join_set.abort_all();
                return Err(err);
            }
            Err(join_err) => {
                join_set.abort_all();
                return Err(JuryError::ProviderFailed {
                    provider: "writer-pod".to_owned(),
                    detail: format!("writer pod task failed: {join_err}"),
                });
            }
        };
        done_chunks += 1;
        reporter.progress(
            "brainstorming",
            format!("Brainstormed pod {done_chunks} / {total_chunks}…"),
            done_chunks,
            total_chunks,
        );
        seeds_by_chunk.insert(chunk_idx, chunk_seeds);
    }

    Ok(seeds_by_chunk.into_values().flatten().collect())
}

pub(super) fn read_json_file<T: DeserializeOwned>(path: &Path) -> JuryResult<T> {
    let raw = std::fs::read_to_string(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    Ok(serde_json::from_str(&raw)?)
}

fn normalize_slot_mechanism(slot_tag: &str) -> String {
    let norm = slot_tag.trim().to_ascii_lowercase();
    if norm.is_empty() {
        "compact_badge".to_owned()
    } else {
        norm
    }
}
