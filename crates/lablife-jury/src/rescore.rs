//! Crash-safe resumable 120-card rescoring runner (`lablife-jury rescore-120`) supporting both
//! canonical `data/roles/base.json` and `human-role-calibration-pool.json` (`--pool <path>`).

use crate::clearance::resolve_custom_role_formatting;
use crate::error::{JuryError, JuryResult};
use crate::provider::{DecisionRequest, build_decision2_request_body};
use crate::role_eval::{
    FiveModelPanelResult, PanelModelIds, RawModelScores10, SingleCriticEvaluation,
    write_json_atomically,
};
use crate::role_prompts::{
    SINGLE_CRITIC_SYSTEM_PROMPT, build_single_critic_prompt, single_critic_json_schema,
};
use crate::workflow::{CriticPanelConfig, resolve_default_data_dir};
use jiff::Timestamp;
use lablife_core::{Power, fnv1a_64_bytes};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

pub const RESCORE_SCHEMA_VERSION: u32 = 2;
pub const RESCORE_DEFAULT_STUDY_ID: &str = "recalibration-v2-raw-120";
pub const RESCORE_RAW10_FORMULA: &str = "0.55 * labyrinthWit10 + 0.45 * deckFitAndAppeal10";
pub const RESCORE_DEFAULT_FILENAME: &str = "recalibration-v2-raw-120.json";
pub const RESCORE_DEFAULT_CONCURRENCY: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RescoreTargetRole {
    pub id: String,
    pub role_key: String,
    pub powers: [Power; 2],
    pub flat_name: String,
    pub print_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rescore120CardResult {
    pub id: String,
    pub role_key: String,
    pub powers: [Power; 2],
    pub flat_name: String,
    pub print_name: String,
    pub scored_at: String,
    pub elapsed_ms: u64,
    pub panel: FiveModelPanelResult,
    pub raw10: RawModelScores10,
    pub mean_punch10: f64,
    pub mean_appeal10: f64,
    pub inhabitable_agency10: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RescoreSourceProvenance {
    pub path: String,
    pub fnv1a64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rescore120Checkpoint {
    pub schema_version: u32,
    pub study_id: String,
    pub generated_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub sources: Vec<RescoreSourceProvenance>,
    pub prompt_fnv1a64: String,
    pub raw10_formula: String,
    pub is_mock: bool,
    pub panel_models: PanelModelIds,
    pub total_target_cards: usize,
    pub completed_count: usize,
    #[serde(default)]
    pub failed_cards: BTreeMap<String, String>,
    #[serde(default)]
    pub cards: BTreeMap<String, Rescore120CardResult>,
}

#[derive(Debug, Clone)]
pub struct Rescore120Input {
    pub roles_path: PathBuf,
    pub pool_path: Option<PathBuf>,
    pub out_path: PathBuf,
    pub limit: Option<usize>,
    pub concurrency: usize,
    pub mock_panel: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rescore120Output {
    pub ok: bool,
    pub is_mock: bool,
    pub out_path: String,
    pub source_path: String,
    pub total_target_cards: usize,
    pub skipped_existing_count: usize,
    pub newly_scored_count: usize,
    pub completed_count: usize,
    pub failed_count: usize,
    pub elapsed_ms: u64,
    pub panel_models: PanelModelIds,
}

#[derive(Debug, Deserialize)]
struct CanonicalRolesFile {
    roles: Vec<CanonicalRoleRow>,
}

#[derive(Debug, Deserialize)]
struct CanonicalRoleRow {
    id: String,
    powers: [Power; 2],
    name: String,
}

#[derive(Debug, Deserialize)]
struct CalibrationPoolFile {
    roles: Vec<CalibrationPoolRow>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CalibrationPoolRow {
    role_key: String,
    card_id: String,
    powers: [Power; 2],
    flat_name: String,
    print_name: String,
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn fnv1a64_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a_64_bytes(bytes))
}

const PROMPT_HASH_PLACEHOLDER: &str = "__PROMPT_HASH_PLACEHOLDER__";

/// Combines all rendered prompt/schema/wrapper components into a deterministic FNV-1a 64-bit hex digest.
#[must_use]
pub fn hash_rescore_prompt_components(
    system_prompt: &str,
    critic_prompt: &str,
    critic_schema_json: &str,
    decision2_body_json: &str,
) -> String {
    let mut buf = String::with_capacity(
        system_prompt.len()
            + critic_prompt.len()
            + critic_schema_json.len()
            + decision2_body_json.len()
            + 16,
    );
    for (tag, part) in [
        ("sys:", system_prompt),
        ("critic:", critic_prompt),
        ("schema:", critic_schema_json),
        ("d2:", decision2_body_json),
    ] {
        buf.push_str(tag);
        buf.push_str(part);
        buf.push('\n');
    }
    fnv1a64_hex(buf.as_bytes())
}

/// Computes the deterministic provenance hash over the exact built critic system prompt,
/// critic prompt template (bible + wrapper), critic JSON schema, and Decision2 request body
/// (preamble + wrapper + instructions + rubrics) so any single-byte edit invalidates the cache.
pub fn compute_rescore_prompt_fnv1a64() -> JuryResult<String> {
    let critic_prompt =
        build_single_critic_prompt([Power::Logic, Power::Wit], PROMPT_HASH_PLACEHOLDER)?;
    let critic_schema_json = serde_json::to_string(&single_critic_json_schema())?;
    let decision2_body = build_decision2_request_body(&DecisionRequest {
        model: String::new(),
        powers: [Power::Logic, Power::Wit],
        flat_name: PROMPT_HASH_PLACEHOLDER.to_owned(),
        timeout_secs: 0,
    })?;
    let decision2_body_json = serde_json::to_string(&decision2_body)?;
    Ok(hash_rescore_prompt_components(
        SINGLE_CRITIC_SYSTEM_PROMPT,
        &critic_prompt,
        &critic_schema_json,
        &decision2_body_json,
    ))
}

#[must_use]
pub fn default_rescore_out_path() -> PathBuf {
    resolve_default_data_dir()
        .join("audience")
        .join(RESCORE_DEFAULT_FILENAME)
}

/// Loads target roles from canonical `data/roles/base.json`, returning raw file hash + targets.
pub fn load_rescore_targets_from_base_json(
    path: &Path,
) -> JuryResult<(String, Vec<RescoreTargetRole>)> {
    let raw = std::fs::read_to_string(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let source_hash = fnv1a64_hex(raw.as_bytes());
    let parsed: CanonicalRolesFile = serde_json::from_str(&raw)?;
    let mut targets = Vec::with_capacity(parsed.roles.len());
    for row in parsed.roles {
        let formatted = resolve_custom_role_formatting(&row.name)?;
        let role_key = format!("{}::{}", row.id, formatted.flat_name);
        targets.push(RescoreTargetRole {
            id: row.id,
            role_key,
            powers: row.powers,
            flat_name: formatted.flat_name,
            print_name: formatted.print_name,
        });
    }
    Ok((source_hash, targets))
}

/// Loads target roles from `human-role-calibration-pool.json`, preserving exact `roleKey`s.
pub fn load_rescore_targets_from_pool_json(
    path: &Path,
) -> JuryResult<(String, Vec<RescoreTargetRole>)> {
    let raw = std::fs::read_to_string(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let source_hash = fnv1a64_hex(raw.as_bytes());
    let parsed: CalibrationPoolFile = serde_json::from_str(&raw)?;
    let mut targets = Vec::with_capacity(parsed.roles.len());
    for row in parsed.roles {
        if row.role_key.trim().is_empty() || row.card_id.trim().is_empty() {
            return Err(JuryError::InvalidInput(
                "calibration pool entry has empty roleKey or cardId".to_owned(),
            ));
        }
        targets.push(RescoreTargetRole {
            id: row.card_id,
            role_key: row.role_key,
            powers: row.powers,
            flat_name: row.flat_name,
            print_name: row.print_name,
        });
    }
    Ok((source_hash, targets))
}

/// Projects a 5-model panel evaluation onto canonical `[grok, fable, astra, carbon, decision2]`
/// raw `1..=10` scores using the shared `0.55 * labyrinthWit10 + 0.45 * deckFitAndAppeal10` blend.
#[must_use]
pub(crate) fn score_panel_raw10(panel: &FiveModelPanelResult) -> RawModelScores10 {
    let comb = |ev: &SingleCriticEvaluation| -> f64 {
        round2(0.55 * ev.labyrinth_wit10 + 0.45 * ev.deck_fit_and_appeal10)
    };
    RawModelScores10 {
        grok: comb(&panel.grok),
        fable: comb(&panel.fable),
        astra: comb(&panel.astra),
        carbon: comb(&panel.carbon),
        decision2: round2(panel.decision2.score10_equiv),
    }
}

fn summarize_card_result(
    target: RescoreTargetRole,
    panel: FiveModelPanelResult,
    scored_at: String,
    elapsed_ms: u64,
) -> Rescore120CardResult {
    let raw10 = score_panel_raw10(&panel);
    let mean_punch10 = round2(
        (panel.grok.labyrinth_wit10
            + panel.fable.labyrinth_wit10
            + panel.astra.labyrinth_wit10
            + panel.carbon.labyrinth_wit10)
            / 4.0,
    );
    let mean_appeal10 = round2(
        (panel.grok.deck_fit_and_appeal10
            + panel.fable.deck_fit_and_appeal10
            + panel.astra.deck_fit_and_appeal10
            + panel.carbon.deck_fit_and_appeal10)
            / 4.0,
    );
    let inhabitable_agency10 = round2(
        (panel.grok.inhabitable_agency10
            + panel.fable.inhabitable_agency10
            + panel.astra.inhabitable_agency10
            + panel.carbon.inhabitable_agency10
            + (1.0 + 2.25 * (panel.decision2.agency1_to5 - 1.0)))
            / 5.0,
    );
    Rescore120CardResult {
        id: target.id,
        role_key: target.role_key,
        powers: target.powers,
        flat_name: target.flat_name,
        print_name: target.print_name,
        scored_at,
        elapsed_ms,
        panel,
        raw10,
        mean_punch10,
        mean_appeal10,
        inhabitable_agency10,
    }
}

fn load_or_init_checkpoint(
    out_path: &Path,
    source_path: &Path,
    source_hash: &str,
    prompt_hash: &str,
    is_mock: bool,
    panel_models: &PanelModelIds,
    targets: &[RescoreTargetRole],
) -> JuryResult<Rescore120Checkpoint> {
    let source_path_str = source_path.display().to_string();
    if !out_path.exists() {
        let now = Timestamp::now().to_string();
        return Ok(Rescore120Checkpoint {
            schema_version: RESCORE_SCHEMA_VERSION,
            study_id: RESCORE_DEFAULT_STUDY_ID.to_owned(),
            generated_at: now.clone(),
            updated_at: now,
            sources: vec![RescoreSourceProvenance {
                path: source_path_str,
                fnv1a64: source_hash.to_owned(),
            }],
            prompt_fnv1a64: prompt_hash.to_owned(),
            raw10_formula: RESCORE_RAW10_FORMULA.to_owned(),
            is_mock,
            panel_models: panel_models.clone(),
            total_target_cards: targets.len(),
            completed_count: 0,
            failed_cards: BTreeMap::new(),
            cards: BTreeMap::new(),
        });
    }

    let raw = std::fs::read_to_string(out_path).map_err(|source| JuryError::Io {
        path: out_path.display().to_string(),
        source,
    })?;
    let mut existing: Rescore120Checkpoint = serde_json::from_str(&raw)?;
    if existing.schema_version != RESCORE_SCHEMA_VERSION {
        return Err(JuryError::InvalidInput(format!(
            "checkpoint `{}` has schemaVersion {} (expected {RESCORE_SCHEMA_VERSION})",
            out_path.display(),
            existing.schema_version
        )));
    }
    if existing.is_mock != is_mock {
        return Err(JuryError::InvalidInput(format!(
            "refusing to mix mock={} checkpoint `{}` with is_mock={is_mock} run",
            existing.is_mock,
            out_path.display()
        )));
    }
    if existing.panel_models != *panel_models {
        return Err(JuryError::InvalidInput(format!(
            "checkpoint `{}` panelModels mismatch; use a fresh --out path",
            out_path.display()
        )));
    }
    if existing.prompt_fnv1a64 != prompt_hash {
        return Err(JuryError::InvalidInput(format!(
            "checkpoint `{}` promptFnv1a64 `{}` does not match current prompt (`{prompt_hash}`); use a fresh --out path",
            out_path.display(),
            existing.prompt_fnv1a64
        )));
    }
    // Allow multi-source top-ups (e.g. calibration pool -> canonical base.json) that skip
    // overlapping roleKeys, while failing loudly if the same source path mutated on disk.
    if let Some(prev) = existing.sources.iter().find(|s| s.path == source_path_str) {
        if prev.fnv1a64 != source_hash {
            return Err(JuryError::InvalidInput(format!(
                "checkpoint `{}` recorded source `{source_path_str}` with fnv1a64 `{}` but file is now `{source_hash}`; use a fresh --out path",
                out_path.display(),
                prev.fnv1a64
            )));
        }
    } else {
        existing.sources.push(RescoreSourceProvenance {
            path: source_path_str,
            fnv1a64: source_hash.to_owned(),
        });
    }
    let union_keys: BTreeSet<&str> = existing
        .cards
        .keys()
        .chain(existing.failed_cards.keys())
        .map(String::as_str)
        .chain(targets.iter().map(|t| t.role_key.as_str()))
        .collect();
    existing.total_target_cards = union_keys.len();
    Ok(existing)
}

/// Runs the crash-safe resumable 120-card rescoring workflow using environment-configured providers.
pub async fn run_rescore_120_workflow(input: &Rescore120Input) -> JuryResult<Rescore120Output> {
    let panel_cfg = Arc::new(CriticPanelConfig::resolve(input.mock_panel)?);
    run_rescore_120_with_panel(input, panel_cfg).await
}

/// Runs the crash-safe resumable 120-card rescoring workflow with an injected [`CriticPanelConfig`].
pub async fn run_rescore_120_with_panel(
    input: &Rescore120Input,
    panel_cfg: Arc<CriticPanelConfig>,
) -> JuryResult<Rescore120Output> {
    let started = Instant::now();
    let (source_path, (source_hash, mut targets)) = if let Some(pool_path) = &input.pool_path {
        (
            pool_path.as_path(),
            load_rescore_targets_from_pool_json(pool_path)?,
        )
    } else {
        (
            input.roles_path.as_path(),
            load_rescore_targets_from_base_json(&input.roles_path)?,
        )
    };
    if let Some(lim) = input.limit {
        targets.truncate(lim);
    }

    let prompt_hash = compute_rescore_prompt_fnv1a64()?;
    let panel_models = panel_cfg.model_ids();
    let mut checkpoint = load_or_init_checkpoint(
        &input.out_path,
        source_path,
        &source_hash,
        &prompt_hash,
        input.mock_panel,
        &panel_models,
        &targets,
    )?;

    let total_target = checkpoint.total_target_cards;
    let source_target_count = targets.len();
    let pending: Vec<RescoreTargetRole> = targets
        .into_iter()
        .filter(|t| !checkpoint.cards.contains_key(&t.role_key))
        .collect();
    let skipped_existing_count = source_target_count - pending.len();

    let concurrency = input.concurrency.max(1);
    let sem = Arc::new(Semaphore::new(concurrency));
    let mut join_set: JoinSet<(RescoreTargetRole, u64, JuryResult<FiveModelPanelResult>)> =
        JoinSet::new();

    for target in pending {
        let sem = Arc::clone(&sem);
        let panel_cfg = Arc::clone(&panel_cfg);
        join_set.spawn(async move {
            let Ok(_permit) = sem.acquire_owned().await else {
                return (
                    target,
                    0,
                    Err(JuryError::ProviderFailed {
                        provider: "rescore-120".to_owned(),
                        detail: "concurrency semaphore closed".to_owned(),
                    }),
                );
            };
            let card_started = Instant::now();
            let res = panel_cfg
                .evaluate_single_role(target.powers, &target.flat_name)
                .await;
            let elapsed_ms = card_started.elapsed().as_millis() as u64;
            (target, elapsed_ms, res)
        });
    }

    let mut newly_scored_count = 0usize;
    let mut failed_this_run = 0usize;
    let flush_batch = input.concurrency.clamp(1, 16).max(4);
    let mut dirty_since_flush = 0usize;
    let mut last_flush = Instant::now();
    let flush_interval = Duration::from_secs(2);

    while !join_set.is_empty() {
        let joined_opt = if dirty_since_flush > 0 {
            let remaining = flush_interval.saturating_sub(last_flush.elapsed());
            tokio::select! {
                res = join_set.join_next() => res,
                () = tokio::time::sleep(remaining) => {
                    write_json_atomically(&input.out_path, &checkpoint)?;
                    dirty_since_flush = 0;
                    last_flush = Instant::now();
                    continue;
                }
            }
        } else {
            join_set.join_next().await
        };
        let Some(joined) = joined_opt else {
            break;
        };
        let (target, elapsed_ms, outcome) = match joined {
            Ok(tuple) => tuple,
            Err(join_err) => {
                join_set.abort_all();
                let flush_note = if dirty_since_flush > 0 {
                    match write_json_atomically(&input.out_path, &checkpoint) {
                        Ok(()) => String::new(),
                        Err(flush_err) => format!(" (checkpoint flush also failed: {flush_err})"),
                    }
                } else {
                    String::new()
                };
                return Err(JuryError::ProviderFailed {
                    provider: "rescore-120".to_owned(),
                    detail: format!("rescore worker task panicked/aborted: {join_err}{flush_note}"),
                });
            }
        };
        let now = Timestamp::now().to_string();
        match outcome {
            Ok(panel) => {
                let role_key = target.role_key.clone();
                let card_result = summarize_card_result(target, panel, now.clone(), elapsed_ms);
                checkpoint.failed_cards.remove(&role_key);
                checkpoint.cards.insert(role_key, card_result);
                newly_scored_count += 1;
            }
            Err(err) => {
                checkpoint
                    .failed_cards
                    .insert(target.role_key, err.to_string());
                failed_this_run += 1;
            }
        }
        checkpoint.completed_count = checkpoint.cards.len();
        checkpoint.updated_at = now;
        dirty_since_flush += 1;
        if dirty_since_flush >= flush_batch || last_flush.elapsed() >= flush_interval {
            write_json_atomically(&input.out_path, &checkpoint)?;
            dirty_since_flush = 0;
            last_flush = Instant::now();
        }
    }
    if dirty_since_flush > 0 {
        write_json_atomically(&input.out_path, &checkpoint)?;
    }

    let failed_count = checkpoint.failed_cards.len();
    if failed_this_run > 0 {
        return Err(JuryError::ProviderFailed {
            provider: "rescore-120".to_owned(),
            detail: format!(
                "{failed_this_run} card(s) failed ({}/{} completed and saved to `{}`); re-run to resume remaining cards",
                checkpoint.completed_count,
                total_target,
                input.out_path.display()
            ),
        });
    }

    Ok(Rescore120Output {
        ok: failed_count == 0,
        is_mock: input.mock_panel,
        out_path: input.out_path.display().to_string(),
        source_path: source_path.display().to_string(),
        total_target_cards: total_target,
        skipped_existing_count,
        newly_scored_count,
        completed_count: checkpoint.completed_count,
        failed_count,
        elapsed_ms: started.elapsed().as_millis() as u64,
        panel_models,
    })
}
