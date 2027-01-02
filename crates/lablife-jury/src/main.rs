#![forbid(unsafe_code)]

use anyhow::Result;
use clap::{Parser, Subcommand};
use jiff::Timestamp;
use lablife_jury::{
    AudienceArtifactPaths, BenchmarkPanelInput, BenchmarkReportInput, CriticVendor,
    DEFAULT_BOOTSTRAP_DRAWS, DEFAULT_BOOTSTRAP_SEED, DEFAULT_DECISION2_MODEL,
    DEFAULT_SAFE_MARGIN_MM, EvalRoleWorkflowInput, GenRolesWorkflowInput, PublishAuditInput,
    RESCORE_DEFAULT_CONCURRENCY, RecalibrateAlignArg, RecalibratePanelInput, Rescore120Input,
    audit_roles_json_file, default_rescore_out_path, evaluate_canonical_icon_system,
    format_benchmark_report_summary, format_recalibrate_summary, load_queued_gen_request,
    resolve_custom_role_formatting, run_benchmark_panel, run_benchmark_report, run_calibrate_files,
    run_eval_role_workflow, run_gen_roles_workflow, run_publish_audit, run_recalibrate_panel,
    run_rescore_120_workflow, write_json_atomically,
};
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
    /// Audit all 16 canonical locked icons for readability (WCAG/ink balance), Machado 2009 CVD context, and informational rotational overlap.
    AuditIcons {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Measure Role Hexagon print clearance for single role text (--text) or an entire roles JSON file (--roles), separating hard border clips from safe-margin advisories.
    #[command(group(
        clap::ArgGroup::new("clearance_target")
            .required(true)
            .args(["text", "roles"])
    ))]
    CheckClearance {
        #[arg(long)]
        text: Option<String>,
        #[arg(long)]
        roles: Option<PathBuf>,
        #[arg(long, default_value_t = DEFAULT_SAFE_MARGIN_MM)]
        safe_margin_mm: f64,
    },
    /// Compute human-vs-model PPI++ calibration summary from a ratings store, calibration pool, and/or audit JSON.
    Calibrate {
        #[arg(long)]
        ratings: PathBuf,
        #[arg(long, alias = "all120")]
        audit: Option<PathBuf>,
        #[arg(long)]
        pool: Option<PathBuf>,
        #[arg(long, default_value_t = false)]
        allow_unmatched: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Rescore all 120 canonical roles (or a calibration pool via --pool) with crash-safe resume.
    #[command(name = "rescore-120")]
    Rescore120 {
        #[arg(long, default_value = "data/roles/base.json")]
        roles: PathBuf,
        #[arg(long)]
        pool: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = RESCORE_DEFAULT_CONCURRENCY)]
        concurrency: usize,
        #[arg(long)]
        mock_panel: bool,
    },
    /// Fit leak-free LOCO 2-human judge weights & PPI++ diagnostics via `lablife-audience`.
    #[command(name = "recalibrate-panel")]
    RecalibratePanel {
        #[arg(long)]
        raw: PathBuf,
        #[arg(long)]
        ratings: PathBuf,
        #[arg(long)]
        pool: PathBuf,
        #[arg(long)]
        roles: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, value_enum, default_value_t = RecalibrateAlignArg::MeanOffset)]
        alignment: RecalibrateAlignArg,
        #[arg(long, default_value_t = 0.6)]
        mike_weight: f64,
        #[arg(long, default_value_t = false)]
        allow_partial: bool,
    },
    /// Publish Prompt-v2 canonical audit and 2-human PPI++ study JSON files atomically.
    #[command(name = "publish-audit")]
    PublishAudit {
        #[arg(long)]
        raw: PathBuf,
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        ratings: PathBuf,
        #[arg(long)]
        pool: PathBuf,
        #[arg(long)]
        pilot: PathBuf,
        #[arg(long, default_value = "data/roles/base.json")]
        roles: PathBuf,
        #[arg(long)]
        existing_audit: Option<PathBuf>,
        #[arg(long)]
        existing_ppi: Option<PathBuf>,
        #[arg(long)]
        out_audit: PathBuf,
        #[arg(long)]
        out_ppi: PathBuf,
    },
    /// Run resumable expanded `gemini-decision-2` + extra Prompt-v2 critic benchmark (e.g. `gemini-4-neon`, `grok-5`).
    #[command(name = "benchmark-panel")]
    BenchmarkPanel {
        #[arg(long)]
        pool: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long, default_value_t = 4)]
        concurrency: usize,
        #[arg(long, default_value_t = false)]
        run_decision2_exp: bool,
        #[arg(long, default_value = DEFAULT_DECISION2_MODEL)]
        decision2_model: String,
        #[arg(long, default_value_t = false)]
        include_choices: bool,
        #[arg(long = "extra-gemini-model")]
        extra_gemini_models: Vec<String>,
        #[arg(long = "extra-openrouter-model")]
        extra_openrouter_models: Vec<String>,
        #[arg(long = "extra-xai-model")]
        extra_xai_models: Vec<String>,
        #[arg(long = "extra-anthropic-model")]
        extra_anthropic_models: Vec<String>,
    },
    /// Run committed Rust zero-leakage nested LOCO + group-clustered bootstrap report over v4 benchmark JSON.
    #[command(name = "benchmark-report")]
    BenchmarkReport {
        #[arg(long)]
        v4_raw: PathBuf,
        #[arg(long)]
        v3_raw: PathBuf,
        #[arg(long)]
        pool: PathBuf,
        #[arg(long)]
        ratings: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = DEFAULT_BOOTSTRAP_DRAWS)]
        bootstrap_draws: usize,
        #[arg(long, default_value_t = DEFAULT_BOOTSTRAP_SEED)]
        bootstrap_seed: u64,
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
        Command::CheckClearance {
            text,
            roles,
            safe_margin_mm,
        } => {
            if let Some(raw_text) = text {
                if !safe_margin_mm.is_finite() || safe_margin_mm < 0.0 {
                    anyhow::bail!(
                        "safe_margin_mm must be finite and non-negative, got {safe_margin_mm}"
                    );
                }
                let mut formatted = resolve_custom_role_formatting(&raw_text)?;
                formatted.safe_margin_mm = safe_margin_mm;
                formatted.clearance_status =
                    lablife_jury::classify_clearance(formatted.min_clearance_mm, safe_margin_mm);
                println!("{}", serde_json::to_string_pretty(&formatted)?);
            } else if let Some(roles_path) = roles {
                let report = audit_roles_json_file(&roles_path, safe_margin_mm)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
            }
            Ok(())
        }
        Command::Calibrate {
            ratings,
            audit,
            pool,
            allow_unmatched,
            out,
        } => {
            let summary =
                run_calibrate_files(&ratings, audit.as_deref(), pool.as_deref(), allow_unmatched)?;
            if summary.dropped_rating_count > 0 {
                eprintln!(
                    "warning: dropped {} unmatched human ratings (--allow-unmatched set); sample role keys: [{}]",
                    summary.dropped_rating_count,
                    summary.dropped_role_keys.join(", ")
                );
            }
            if let Some(path) = out {
                write_json_atomically(&path, &summary)?;
            }
            println!("{}", serde_json::to_string_pretty(&summary)?);
            Ok(())
        }
        Command::Rescore120 {
            roles,
            pool,
            out,
            limit,
            concurrency,
            mock_panel,
        } => {
            let result = run_rescore_120_workflow(&Rescore120Input {
                roles_path: roles,
                pool_path: pool,
                out_path: out.unwrap_or_else(default_rescore_out_path),
                limit,
                concurrency,
                mock_panel,
            })
            .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
            Ok(())
        }
        Command::RecalibratePanel {
            raw,
            ratings,
            pool,
            roles,
            out,
            alignment,
            mike_weight,
            allow_partial,
        } => {
            let report = run_recalibrate_panel(&RecalibratePanelInput {
                raw_path: raw,
                ratings_path: ratings,
                pool_path: pool,
                roles_path: roles,
                out_path: out,
                alignment,
                mike_weight,
                allow_partial,
            })?;
            print!("{}", format_recalibrate_summary(&report));
            Ok(())
        }
        Command::PublishAudit {
            raw,
            report,
            ratings,
            pool,
            pilot,
            roles,
            existing_audit,
            existing_ppi,
            out_audit,
            out_ppi,
        } => {
            let out = run_publish_audit(&PublishAuditInput {
                raw_path: raw,
                report_path: report,
                ratings_path: ratings,
                pool_path: pool,
                pilot_path: pilot,
                roles_path: roles,
                existing_audit_path: existing_audit,
                existing_ppi_path: existing_ppi,
                out_audit_path: out_audit,
                out_ppi_path: out_ppi,
            })?;
            println!("{}", serde_json::to_string_pretty(&out)?);
            Ok(())
        }
        Command::BenchmarkPanel {
            pool,
            out,
            limit,
            concurrency,
            run_decision2_exp,
            decision2_model,
            include_choices,
            extra_gemini_models,
            extra_openrouter_models,
            extra_xai_models,
            extra_anthropic_models,
        } => {
            let mut extra_critics = Vec::with_capacity(
                extra_gemini_models.len()
                    + extra_openrouter_models.len()
                    + extra_xai_models.len()
                    + extra_anthropic_models.len(),
            );
            for m in extra_gemini_models {
                extra_critics.push((CriticVendor::Gemini, m));
            }
            for m in extra_openrouter_models {
                extra_critics.push((CriticVendor::OpenRouter, m));
            }
            for m in extra_xai_models {
                extra_critics.push((CriticVendor::Xai, m));
            }
            for m in extra_anthropic_models {
                extra_critics.push((CriticVendor::Anthropic, m));
            }
            let res = run_benchmark_panel(&BenchmarkPanelInput {
                pool_path: pool,
                out_path: out,
                limit,
                concurrency,
                run_decision2_exp,
                decision2_model,
                include_choices,
                extra_critics,
            })
            .await?;
            println!("{}", serde_json::to_string_pretty(&res)?);
            Ok(())
        }
        Command::BenchmarkReport {
            v4_raw,
            v3_raw,
            pool,
            ratings,
            out,
            bootstrap_draws,
            bootstrap_seed,
        } => {
            let rep = run_benchmark_report(&BenchmarkReportInput {
                v4_raw_path: v4_raw,
                v3_raw_path: v3_raw,
                pool_path: pool,
                ratings_path: ratings,
                out_path: out,
                bootstrap_draws,
                bootstrap_seed,
            })?;
            print!("{}", format_benchmark_report_summary(&rep));
            Ok(())
        }
    }
}
