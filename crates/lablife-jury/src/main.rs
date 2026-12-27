#![forbid(unsafe_code)]

use anyhow::Result;
use clap::{Parser, Subcommand};
use jiff::Timestamp;
use lablife_jury::{
    All120Audit, AudienceArtifactPaths, EvalRoleWorkflowInput, GenRolesWorkflowInput,
    HumanRoleRatingsStore, compute_human_ppi_calibration_summary, evaluate_canonical_icon_system,
    load_queued_gen_request, resolve_custom_role_formatting, run_eval_role_workflow,
    run_gen_roles_workflow, write_json_atomically,
};
use std::collections::HashMap;
use std::path::PathBuf;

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
        } => {
            let out = run_eval_role_workflow(&EvalRoleWorkflowInput {
                card,
                text,
                paths: AudienceArtifactPaths::resolve(wr_path, also_write_path, audit_path),
                dry_run,
                mock_panel,
            })
            .await?;
            println!("{}", serde_json::to_string(&out)?);
            Ok(())
        }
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
            let queued_req =
                load_queued_gen_request(request.as_deref(), cards.as_deref(), per_card)?;
            let out = run_gen_roles_workflow(&GenRolesWorkflowInput {
                request: queued_req,
                per_card_default: per_card,
                status_path: status,
                paths: AudienceArtifactPaths::resolve(wr_path, also_write_path, audit_path),
                dry_run,
                mock_panel,
            })
            .await?;
            println!("{}", serde_json::to_string(&out)?);
            Ok(())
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
