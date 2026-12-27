#![forbid(unsafe_code)]

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use jiff::Timestamp;
use lablife_jury::{
    All120Audit, AnthropicJudgeProvider, CliJudgeProvider, GeminiJudgeProvider,
    HumanRoleRatingsStore, JudgeProvider, JudgeRequest, MockJudgeProvider, QueuedCardPromptSpec,
    QueuedGenRequest, QueuedGenStatus, RawWriterSeed, UpsertOptionMetadata, WritersRoomPayload,
    build_queued_writer_pod_prompt, compute_human_ppi_calibration_summary,
    evaluate_canonical_icon_system, evaluate_single_role_with_providers,
    interleave_seeds_across_writers, resolve_custom_role_formatting, upsert_evaluated_option,
    write_json_atomically,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Parser)]
#[command(name = "lablife-jury", about = "Labyrinth Life role & icon jury CLI")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Evaluate custom role copy on one card across the 5-model critic panel and upsert into Writers' Room.
    EvalRole {
        #[arg(long)]
        card: String,
        #[arg(long)]
        text: String,
        #[arg(long)]
        wr_path: Option<PathBuf>,
        #[arg(long)]
        also_write_path: Option<PathBuf>,
        #[arg(long)]
        audit_path: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        mock_panel: bool,
    },
    /// Brainstorm & evaluate queued role ideas for one or more cards with atomic progress updates.
    GenRoles {
        #[arg(long)]
        request: Option<PathBuf>,
        #[arg(long)]
        status: Option<PathBuf>,
        #[arg(long)]
        cards: Option<String>,
        #[arg(long, default_value_t = 6)]
        per_card: usize,
        #[arg(long)]
        wr_path: Option<PathBuf>,
        #[arg(long)]
        also_write_path: Option<PathBuf>,
        #[arg(long)]
        audit_path: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        mock_panel: bool,
    },
    /// Audit all 16 canonical locked icons for 6-way rotational orthogonality and WCAG contrast.
    AuditIcons {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Measure Role Hexagon print clearance and optimal multi-line wrap for role text.
    CheckClearance {
        #[arg(long)]
        text: String,
    },
    /// Compute human-vs-model PPI++ calibration summary from a ratings store and audit JSON.
    Calibrate {
        #[arg(long)]
        ratings: PathBuf,
        #[arg(long)]
        audit: PathBuf,
    },
}

fn resolve_data_dir() -> PathBuf {
    for key in ["LABLIFE_DATA_DIR", "LLLAB_DATA_DIR"] {
        if let Ok(v) = std::env::var(key)
            && !v.trim().is_empty()
        {
            return PathBuf::from(v.trim());
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_owned());
    PathBuf::from(home).join(".local/share/lablife")
}

fn resolve_audience_paths(
    wr_opt: Option<PathBuf>,
    mirror_opt: Option<PathBuf>,
    audit_opt: Option<PathBuf>,
) -> (PathBuf, PathBuf, PathBuf) {
    let drop_dir = resolve_data_dir().join("audience");
    let repo_dir = PathBuf::from("data/audience");

    let drop_wr = drop_dir.join("role-writers-room-32.json");
    let repo_wr = repo_dir.join("role-writers-room-32.json");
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

    let drop_audit = drop_dir.join("all-120-roles-deck-audit.json");
    let repo_audit = repo_dir.join("all-120-roles-deck-audit.json");
    let audit = audit_opt.unwrap_or_else(|| {
        if drop_audit.exists() {
            drop_audit
        } else {
            repo_audit
        }
    });
    (primary_wr, mirror_wr, audit)
}

fn mock_critic_payload(note: &str, wit: f64, appeal: f64) -> Value {
    json!({
        "note": note,
        "labyrinthWit10": wit,
        "deckFitAndAppeal10": appeal,
        "inhabitableAgency10": 8.6,
        "ontology": "human_vocational_aspirational",
        "worldLayer": "life_navigation_metaphor",
        "register": "deadpan_meta_restraint",
        "humanDomain": "commerce_hustle",
        "comedicDevice": "self_detonating_oxymoron"
    })
}

struct PanelProviders {
    grok: Box<dyn JudgeProvider>,
    fable: Box<dyn JudgeProvider>,
    astra: Box<dyn JudgeProvider>,
    carbon: Box<dyn JudgeProvider>,
}

fn build_panel_providers(mock: bool) -> Result<PanelProviders> {
    if mock {
        return Ok(PanelProviders {
            grok: Box::new(MockJudgeProvider::new("mock-grok", mock_critic_payload("Mock grok note.", 8.1, 8.0))),
            fable: Box::new(MockJudgeProvider::new("mock-fable", mock_critic_payload("Mock fable note.", 8.4, 8.2))),
            astra: Box::new(MockJudgeProvider::new("mock-astra", mock_critic_payload("Mock astra note.", 8.3, 8.1))),
            carbon: Box::new(MockJudgeProvider::new("mock-carbon", mock_critic_payload("Mock carbon note.", 8.0, 7.9))),
        });
    }
    let anthropic = AnthropicJudgeProvider::from_env()
        .context("ANTHROPIC_API_KEY is required for live role evaluation (or pass --mock-panel)")?;
    let gemini = GeminiJudgeProvider::from_env()
        .context("GEMINI_API_KEY is required for live role evaluation (or pass --mock-panel)")?;
    let grok = CliJudgeProvider::new("grok", "grok", Vec::new());
    let carbon = GeminiJudgeProvider::from_env()?;
    Ok(PanelProviders {
        grok: Box::new(grok),
        fable: Box::new(anthropic),
        astra: Box::new(gemini),
        carbon: Box::new(carbon),
    })
}

async fn run_eval_role(
    card: String,
    text: String,
    wr_path: Option<PathBuf>,
    also_write_path: Option<PathBuf>,
    audit_path: Option<PathBuf>,
    dry_run: bool,
    mock_panel: bool,
) -> Result<()> {
    let started = Instant::now();
    let (primary_wr, mirror_wr, audit_file) =
        resolve_audience_paths(wr_path, also_write_path, audit_path);
    let wr_raw = std::fs::read_to_string(&primary_wr)
        .with_context(|| format!("failed reading {}", primary_wr.display()))?;
    let audit_raw = std::fs::read_to_string(&audit_file)
        .with_context(|| format!("failed reading {}", audit_file.display()))?;
    let wr_payload: WritersRoomPayload = serde_json::from_str(&wr_raw)?;
    let all120_audit: All120Audit = serde_json::from_str(&audit_raw)?;
    let audit_card = all120_audit
        .ranked120
        .iter()
        .find(|r| r.id == card)
        .with_context(|| format!("card `{card}` not found in {}", audit_file.display()))?;

    let formatted = resolve_custom_role_formatting(&text)?;
    let providers = build_panel_providers(mock_panel)?;
    let panel = evaluate_single_role_with_providers(
        audit_card.powers,
        &formatted.flat_name,
        (providers.grok.as_ref(), "grok-4.7"),
        (providers.fable.as_ref(), "claude-sonnet-4-5"),
        (providers.astra.as_ref(), "gemini-2.5-pro"),
        (providers.carbon.as_ref(), "gemini-2.5-flash"),
    )
    .await?;

    let (updated_payload, saved_option, updated_card) = upsert_evaluated_option(
        &wr_payload,
        &all120_audit,
        &card,
        &formatted,
        &panel,
        all120_audit.pooled_model_calibration_stats,
        UpsertOptionMetadata::user_custom(),
    )?;

    if !dry_run {
        write_json_atomically(&primary_wr, &updated_payload)?;
        if mirror_wr != primary_wr
            && let Some(parent) = mirror_wr.parent()
            && parent.exists()
        {
            write_json_atomically(&mirror_wr, &updated_payload)?;
        }
    }

    let out = json!({
        "ok": true,
        "dryRun": dry_run,
        "cardId": card,
        "elapsedMs": started.elapsed().as_millis() as u64,
        "formatted": formatted,
        "savedOption": saved_option,
        "optionCountOnCard": updated_card.options.len(),
    });
    println!("{}", serde_json::to_string(&out)?);
    Ok(())
}

fn write_status_if_set(status_path: Option<&Path>, status: &QueuedGenStatus) {
    if let Some(p) = status_path {
        let _ = write_json_atomically(p, status);
    }
}

const WRITER_POD_CHUNK_SIZE: usize = 5;

fn normalize_slot_mechanism(slot_tag: &str) -> String {
    let norm = slot_tag.trim().to_ascii_lowercase();
    if norm.is_empty() {
        "compact_badge".to_owned()
    } else {
        norm
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_gen_roles(
    request_path: Option<PathBuf>,
    status_path: Option<PathBuf>,
    cards_csv: Option<String>,
    per_card: usize,
    wr_path: Option<PathBuf>,
    also_write_path: Option<PathBuf>,
    audit_path: Option<PathBuf>,
    dry_run: bool,
    mock_panel: bool,
) -> Result<()> {
    let started = Instant::now();
    let started_iso = Timestamp::now().to_string();

    let req: QueuedGenRequest = if let Some(rp) = request_path {
        let raw = std::fs::read_to_string(&rp)
            .with_context(|| format!("failed reading {}", rp.display()))?;
        serde_json::from_str(&raw)?
    } else if let Some(csv) = cards_csv {
        let card_ids: Vec<String> = csv
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        if card_ids.is_empty() {
            bail!("--cards must contain at least one card ID");
        }
        QueuedGenRequest {
            job_id: format!("cli-{}", Timestamp::now().as_millisecond()),
            card_ids,
            ideas_per_card: Some(per_card),
            active_flat_names_by_card: BTreeMap::new(),
        }
    } else {
        bail!("provide either --request <path> or --cards base-001,base-002");
    };

    let target_per_card = req.ideas_per_card.unwrap_or(per_card).clamp(1, 12);
    let make_status = |state: &str, phase: &str, label: String, done: usize, total: usize| {
        QueuedGenStatus {
            job_id: req.job_id.clone(),
            state: state.to_owned(),
            pid: Some(std::process::id()),
            started_at: started_iso.clone(),
            updated_at: Timestamp::now().to_string(),
            finished_at: None,
            card_ids: req.card_ids.clone(),
            ideas_per_card_target: target_per_card,
            phase: phase.to_owned(),
            phase_label: label,
            completed_units: done,
            total_units: total,
            cards_updated: None,
            ideas_added_total: None,
            added_by_card: None,
            elapsed_ms: None,
            error: None,
        }
    };

    let res = run_gen_roles_inner(
        &req,
        target_per_card,
        status_path.as_deref(),
        wr_path,
        also_write_path,
        audit_path,
        dry_run,
        mock_panel,
        started,
        &make_status,
    )
    .await;

    if let Err(ref err) = res {
        let mut failed = make_status(
            "failed",
            "error",
            format!("Queued brainstorm failed: {err}"),
            0,
            1,
        );
        failed.finished_at = Some(Timestamp::now().to_string());
        failed.elapsed_ms = Some(started.elapsed().as_millis() as u64);
        failed.error = Some(err.to_string());
        write_status_if_set(status_path.as_deref(), &failed);
    }
    res
}

#[allow(clippy::too_many_arguments)]
async fn run_gen_roles_inner<F>(
    req: &QueuedGenRequest,
    target_per_card: usize,
    status_path: Option<&Path>,
    wr_path: Option<PathBuf>,
    also_write_path: Option<PathBuf>,
    audit_path: Option<PathBuf>,
    dry_run: bool,
    mock_panel: bool,
    started: Instant,
    make_status: &F,
) -> Result<()>
where
    F: Fn(&str, &str, String, usize, usize) -> QueuedGenStatus,
{
    write_status_if_set(
        status_path,
        &make_status(
            "running",
            "starting",
            format!("Preparing brainstorm for {} queued card(s)…", req.card_ids.len()),
            0,
            req.card_ids.len().max(1) * 2,
        ),
    );

    let (primary_wr, mirror_wr, audit_file) =
        resolve_audience_paths(wr_path, also_write_path, audit_path);
    let mut wr_payload: WritersRoomPayload =
        serde_json::from_str(&std::fs::read_to_string(&primary_wr)?)?;
    let all120_audit: All120Audit =
        serde_json::from_str(&std::fs::read_to_string(&audit_file)?)?;
    let providers = build_panel_providers(mock_panel)?;

    let mut pod_specs = Vec::new();
    for cid in &req.card_ids {
        if let Some(row) = all120_audit.ranked120.iter().find(|r| r.id == *cid) {
            let existing = wr_payload
                .cards
                .iter()
                .chain(wr_payload.prior_clinic_cards.iter())
                .find(|c| c.id == *cid)
                .map_or_default(|c| c.options.iter().map(|o| o.flat_name.clone()).collect());
            pod_specs.push(QueuedCardPromptSpec {
                card_id: cid.clone(),
                powers: row.powers,
                current_active_flat_name: req
                    .active_flat_names_by_card
                    .get(cid)
                    .cloned()
                    .unwrap_or_else(|| row.flat_name.clone()),
                existing_option_flats: existing,
            });
        }
    }

    let active_flats: Vec<String> = all120_audit
        .ranked120
        .iter()
        .map(|r| r.flat_name.clone())
        .collect();

    let mut seeds = Vec::new();
    if mock_panel {
        for spec in &pod_specs {
            for k in 0..target_per_card {
                seeds.push(RawWriterSeed {
                    card_id: spec.card_id.clone(),
                    writer: if k % 2 == 0 { "fable-5.2" } else { "astra-6.3" }.to_owned(),
                    slot_tag: "COMPACT_BADGE".to_owned(),
                    raw_line: format!(
                        "a quiet {} inspector {}",
                        spec.powers[0].id(),
                        k + 1
                    ),
                });
            }
        }
    } else {
        let total_chunks = pod_specs.len().div_ceil(WRITER_POD_CHUNK_SIZE).max(1);
        for (chunk_idx, chunk) in pod_specs.chunks(WRITER_POD_CHUNK_SIZE).enumerate() {
            let pod_label = format!("queued-pod-{}-of-{total_chunks}", chunk_idx + 1);
            let writer_prompt =
                build_queued_writer_pod_prompt(chunk, &active_flats, &pod_label, target_per_card)?;
            let scaled_tokens = ((chunk.len() * target_per_card * 140) as u32).clamp(2048, 8192);
            write_status_if_set(
                status_path,
                &make_status(
                    "running",
                    "brainstorming",
                    format!(
                        "Brainstorming pod {} / {} ({} card(s))…",
                        chunk_idx + 1,
                        total_chunks,
                        chunk.len()
                    ),
                    chunk_idx,
                    total_chunks,
                ),
            );
            let writer_req = JudgeRequest {
                model: "claude-sonnet-4-5".to_owned(),
                system_prompt: "You are a Labyrinth Life role writer returning strict JSON."
                    .to_owned(),
                user_prompt: writer_prompt,
                json_schema: None,
                max_tokens: scaled_tokens,
                timeout_secs: 120,
            };
            let pitched = providers.fable.judge_json(&writer_req).await?;
            if let Some(arr) = pitched.get("pitches").and_then(Value::as_array) {
                for item in arr {
                    if let (Some(cid), Some(line)) = (
                        item.get("cardId").and_then(Value::as_str),
                        item.get("rawLine").and_then(Value::as_str),
                    ) {
                        seeds.push(RawWriterSeed {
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
            }
        }
    }

    let ordered_seeds = interleave_seeds_across_writers(&seeds);
    let mut added_by_card: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_added = 0usize;
    let total_units = ordered_seeds.len().max(1);

    for (idx, seed) in ordered_seeds.iter().enumerate() {
        let count_for_card = added_by_card.get(&seed.card_id).copied().unwrap_or(0);
        if count_for_card >= target_per_card {
            continue;
        }
        let Some(audit_card) = all120_audit.ranked120.iter().find(|r| r.id == seed.card_id) else {
            continue;
        };
        let Ok(formatted) = resolve_custom_role_formatting(&seed.raw_line) else {
            continue;
        };
        write_status_if_set(
            status_path,
            &make_status(
                "running",
                "scoring",
                format!("Scoring idea {} / {} on {}…", idx + 1, total_units, seed.card_id),
                idx,
                total_units,
            ),
        );
        let panel = evaluate_single_role_with_providers(
            audit_card.powers,
            &formatted.flat_name,
            (providers.grok.as_ref(), "grok-4.7"),
            (providers.fable.as_ref(), "claude-sonnet-4-5"),
            (providers.astra.as_ref(), "gemini-2.5-pro"),
            (providers.carbon.as_ref(), "gemini-2.5-flash"),
        )
        .await?;
        let mech = normalize_slot_mechanism(&seed.slot_tag);
        let meta = UpsertOptionMetadata {
            mechanism: &mech,
            author_model: &seed.writer,
            is_user_custom: false,
        };
        let (next_wr, _, _) = upsert_evaluated_option(
            &wr_payload,
            &all120_audit,
            &seed.card_id,
            &formatted,
            &panel,
            all120_audit.pooled_model_calibration_stats,
            meta,
        )?;
        wr_payload = next_wr;
        *added_by_card.entry(seed.card_id.clone()).or_insert(0) += 1;
        total_added += 1;
    }

    if !dry_run {
        write_json_atomically(&primary_wr, &wr_payload)?;
        if mirror_wr != primary_wr
            && let Some(parent) = mirror_wr.parent()
            && parent.exists()
        {
            write_json_atomically(&mirror_wr, &wr_payload)?;
        }
    }

    let elapsed_ms = started.elapsed().as_millis() as u64;
    let cards_updated = added_by_card.len();
    let mut done = make_status(
        "succeeded",
        "done",
        format!("Added {total_added} new ideas across {cards_updated} queued card(s)."),
        1,
        1,
    );
    done.finished_at = Some(Timestamp::now().to_string());
    done.cards_updated = Some(cards_updated);
    done.ideas_added_total = Some(total_added);
    done.added_by_card = Some(added_by_card.clone());
    done.elapsed_ms = Some(elapsed_ms);
    write_status_if_set(status_path, &done);

    println!(
        "{}",
        serde_json::to_string(&json!({
            "ok": true,
            "dryRun": dry_run,
            "jobId": req.job_id,
            "cardsUpdated": cards_updated,
            "ideasAddedTotal": total_added,
            "addedByCard": added_by_card,
            "elapsedMs": elapsed_ms,
        }))?
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::EvalRole {
            card,
            text,
            wr_path,
            also_write_path,
            audit_path,
            dry_run,
            mock_panel,
        } => run_eval_role(card, text, wr_path, also_write_path, audit_path, dry_run, mock_panel).await,
        Command::GenRoles {
            request,
            status,
            cards,
            per_card,
            wr_path,
            also_write_path,
            audit_path,
            dry_run,
            mock_panel,
        } => {
            run_gen_roles(
                request,
                status,
                cards,
                per_card,
                wr_path,
                also_write_path,
                audit_path,
                dry_run,
                mock_panel,
            )
            .await
        }
        Command::AuditIcons { out } => {
            let report = evaluate_canonical_icon_system(&Timestamp::now().to_string());
            if let Some(path) = out {
                write_json_atomically(&path, &report)?;
            }
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        Command::CheckClearance { text } => {
            let formatted = resolve_custom_role_formatting(&text)?;
            println!("{}", serde_json::to_string_pretty(&formatted)?);
            Ok(())
        }
        Command::Calibrate { ratings, audit } => {
            let store: HumanRoleRatingsStore =
                serde_json::from_str(&std::fs::read_to_string(&ratings)?)?;
            let all120: All120Audit = serde_json::from_str(&std::fs::read_to_string(&audit)?)?;
            let model_map: HashMap<String, f64> = all120
                .ranked120
                .iter()
                .map(|r| (format!("{}::{}", r.id, r.flat_name), r.deck_composite100))
                .collect();
            let summary = compute_human_ppi_calibration_summary(&store, &model_map);
            println!("{}", serde_json::to_string_pretty(&summary)?);
            Ok(())
        }
    }
}
