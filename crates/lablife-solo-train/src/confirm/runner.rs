//! Isolated fixed-manifest confirmation runner (`lablife-solo-az confirm`).
//!
//! Evaluates every config across all 5 matched tiers (`Rnd`, `Grd`, `Clb32`, `Exp128`, `Orc128`)
//! plus every enabled ablation independently (and an identity no-op ablation positive/negative
//! control) on fresh non-overlapping deals using hashed independent action RNG streams.

use super::manifest::{load_confirm_manifest, validate_confirm_args};
use super::report::{
    ConfirmEntrySummary, ConfirmSummaryReport, IdentityControlResult, build_contrasts,
    discordant_counts, to_tier_stats, write_jsonl_atomic,
};
use super::stats::{
    DirectionalAblationSummary, PerSeedMeta, PerSeedRecord, ablation_expected_sign,
    compute_mn_neutralized_total, mcnemar_exact_two_sided_p, reconcile_per_seed_summary,
};
use crate::bayes::{
    DEFAULT_SOLO_VOTER_SHARE, evaluate_audience_bundle, signature_ablations_for, to_config_row,
    to_eval_row, to_score_row,
};
use crate::provenance::{capture_run_metadata_exact, compute_file_sha256};
use crate::rng_seed::{SoloRngPurpose, derive_solo_action_seed};
use anyhow::{Context, Result};
use clap::{Args, ValueEnum};
use jiff::Timestamp;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{CardDef, default_canonical_deck};
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{
    SoloAblationSignal, SoloAgentConfig, SoloAgentTier, SoloEvalSummary, SoloGameResult,
    compute_solo_score, measure_paired_crn_policy_jsd_seed, play_solo_game, reduce_jsd_samples,
    summarize_results,
};
use lablife_store::io::write_json_atomic;
use lablife_store::solo::{SoloAblationRow, SoloSqliteWriter};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Deck generation strategy for confirmation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConfirmDeckMode {
    /// Fixed `solo-canonical-v1` deck matching research waves for controlled replication.
    Canonical,
    /// Per-seed deck matching Playtest's `presets.rs` distribution for transfer verification.
    PerSeed,
}

impl ConfirmDeckMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Canonical => "canonical",
            Self::PerSeed => "per-seed",
        }
    }
}

/// CLI arguments for `lablife-solo-az confirm`.
#[derive(Debug, Clone, Args)]
pub struct ConfirmArgs {
    /// Frozen JSON confirmation manifest path.
    #[arg(long)]
    pub manifest: PathBuf,
    /// Isolated output directory (`confirm.sqlite`, `per_seed.jsonl`, `summary.json`).
    #[arg(long)]
    pub out_dir: PathBuf,
    /// Fresh deals evaluated per tier, config, and ablation.
    #[arg(long, default_value_t = 192)]
    pub games: u32,
    #[arg(long, default_value_t = 6)]
    pub threads: usize,
    /// Deck generation mode: `canonical` (research replication) or `per-seed` (Playtest transfer).
    #[arg(long, value_enum, default_value_t = ConfirmDeckMode::Canonical)]
    pub deck_mode: ConfirmDeckMode,
    /// Fresh deal namespace (must not collide with `solo-bayes-high` or `solo-bayes-screen`).
    #[arg(long, default_value = "solo-confirm-v1")]
    pub seed_namespace: String,
    /// Seeds for paired CRN policy JSD (`0` = match `--games`).
    #[arg(long, default_value_t = 0)]
    pub jsd_seeds: u32,
    #[arg(long, default_value_t = 7.40)]
    pub base_mp_bgg: f64,
    #[arg(long, default_value_t = DEFAULT_SOLO_VOTER_SHARE)]
    pub solo_voter_share: f64,
    /// Skip the identity no-op ablation control (default: always run).
    #[arg(long, default_value_t = false)]
    pub skip_identity_control: bool,
    /// Bootstrap resamples for paired 95% confidence intervals.
    #[arg(long, default_value_t = 2000)]
    pub bootstrap_resamples: usize,
}

/// Canonical fresh deal namespace for `(seed_namespace, mode_id)`.
#[must_use]
pub fn mode_confirm_namespace(seed_namespace: &str, mode_id: &str) -> String {
    format!("{seed_namespace}-{mode_id}")
}

#[derive(Debug, Clone, Copy)]
struct TierEvalCtx<'a> {
    entry_id: &'a str,
    cfg: &'a SoloConfig,
    canonical_cards: Option<&'a Arc<[CardDef]>>,
    tier: SoloAgentTier,
    ablation_tag: Option<&'a str>,
    games: u32,
    ns: &'a str,
    deck_mode: ConfirmDeckMode,
}

fn eval_tier_with_records(ctx: TierEvalCtx<'_>) -> Result<(SoloEvalSummary, Vec<PerSeedRecord>)> {
    let TierEvalCtx {
        entry_id,
        cfg,
        canonical_cards,
        tier,
        ablation_tag,
        games,
        ns,
        deck_mode,
    } = ctx;
    let agent = SoloAgentConfig::for_tier(tier);
    let tier_str = tier.as_str();
    let cfg_id = cfg.config_id();
    let arch = cfg.archetype.key();

    let per_game: Result<Vec<(u32, String, u64, SoloGameResult)>, _> = (0..games)
        .into_par_iter()
        .map(|i| {
            let deal_seed = format!("{ns}:{i}");
            let cards = if let Some(c) = canonical_cards {
                Arc::clone(c)
            } else {
                default_canonical_deck(&deal_seed, DeckGenerationConfig::default())
                    .map_err(|e| anyhow::anyhow!("per-seed deck `{deal_seed}`: {e}"))?
                    .0
            };
            let act_seed = derive_solo_action_seed(ns, i, SoloRngPurpose::GameAction, tier_str);
            let res = play_solo_game(&deal_seed, cfg.clone(), cards, agent, act_seed)
                .map_err(|e| anyhow::anyhow!("eval `{}` ({tier_str}) seed {i}: {e}", cfg.label))?;
            Ok::<_, anyhow::Error>((i, deal_seed, act_seed, res))
        })
        .collect();
    let mut rows = per_game?;
    rows.sort_by_key(|(i, _, _, _)| *i);

    let results: Vec<SoloGameResult> = rows.iter().map(|(_, _, _, r)| r.clone()).collect();
    let summary = summarize_results(cfg, tier, &results);
    let records: Vec<PerSeedRecord> = rows
        .into_iter()
        .map(|(i, deal_seed, act_seed, r)| {
            PerSeedRecord::from_game_result(
                PerSeedMeta {
                    entry_id,
                    config_id: &cfg_id,
                    archetype: arch,
                    tier: tier_str,
                    ablation: ablation_tag,
                    seed_idx: i,
                    deal_seed: &deal_seed,
                    action_seed: act_seed,
                    deck_mode: deck_mode.as_str(),
                },
                &r,
            )
        })
        .collect();
    reconcile_per_seed_summary(&records, &summary)?;
    Ok((summary, records))
}

fn measure_confirm_jsd(
    base: &SoloConfig,
    ablated: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    jsd_seeds: u32,
    ns: &str,
) -> Result<f32> {
    let ablated_arc = Arc::new(ablated.clone());
    let agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);
    let per_seed: Result<Vec<(f32, u32)>, _> = (0..jsd_seeds)
        .into_par_iter()
        .map(|i| {
            let deal_seed = format!("{ns}:{i}");
            let cards = if let Some(c) = canonical_cards {
                Arc::clone(c)
            } else {
                default_canonical_deck(&deal_seed, DeckGenerationConfig::default())
                    .map_err(|e| anyhow::anyhow!("per-seed JSD deck `{deal_seed}`: {e}"))?
                    .0
            };
            measure_paired_crn_policy_jsd_seed(base, &ablated_arc, &cards, agent, i, ns)
                .map_err(|e| anyhow::anyhow!("confirm JSD seed {i}: {e}"))
        })
        .collect();
    Ok(reduce_jsd_samples(&per_seed?))
}

fn check_identity_control(
    entry_id: &str,
    cfg: &SoloConfig,
    canonical_cards: Option<&Arc<[CardDef]>>,
    games: u32,
    jsd_seeds: u32,
    ns: &str,
    deck_mode: ConfirmDeckMode,
) -> Result<IdentityControlResult> {
    let (base_ev, base_rec) = eval_tier_with_records(TierEvalCtx {
        entry_id,
        cfg,
        canonical_cards,
        tier: SoloAgentTier::Ismcts128,
        ablation_tag: None,
        games,
        ns,
        deck_mode,
    })?;
    let (copy_ev, copy_rec) = eval_tier_with_records(TierEvalCtx {
        entry_id,
        cfg,
        canonical_cards,
        tier: SoloAgentTier::Ismcts128,
        ablation_tag: Some("identity-control"),
        games,
        ns,
        deck_mode,
    })?;
    let win_delta = f64::from(base_ev.win_rate - copy_ev.win_rate);
    let prog_delta = f64::from(base_ev.avg_progress_norm - copy_ev.avg_progress_norm);
    let (b_only, c_only) = discordant_counts(&base_rec, &copy_rec);
    let jsd = measure_confirm_jsd(cfg, cfg, canonical_cards, jsd_seeds, ns)?;
    let passed = b_only == 0
        && c_only == 0
        && win_delta.abs() < 1e-6
        && prog_delta.abs() < 1e-6
        && f64::from(jsd) < 1e-6;
    Ok(IdentityControlResult {
        entry_id: entry_id.to_owned(),
        games,
        jsd_seeds,
        win_delta,
        progress_delta: prog_delta,
        policy_jsd: f64::from(jsd),
        passed,
    })
}

/// Runs the isolated fixed-manifest confirmation suite and writes `confirm.sqlite`,
/// `per_seed.jsonl`, and `summary.json` into `args.out_dir`.
pub async fn run_confirm(
    args: ConfirmArgs,
    stop_flag: &AtomicBool,
) -> Result<ConfirmSummaryReport> {
    validate_confirm_args(&args)?;
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(args.threads.max(1))
        .stack_size(8 * 1024 * 1024)
        .build_global();

    let (manifest, _raw_manifest) = load_confirm_manifest(&args.manifest)?;
    let manifest_sha256 = compute_file_sha256(&args.manifest)?;
    let binary_sha256 = std::env::current_exe()
        .ok()
        .and_then(|p| compute_file_sha256(&p).ok());
    let jsd_seeds = if args.jsd_seeds == 0 {
        args.games
    } else {
        args.jsd_seeds.min(args.games)
    };

    std::fs::create_dir_all(&args.out_dir)
        .with_context(|| format!("create confirm out_dir {}", args.out_dir.display()))?;
    let db_path = args.out_dir.join("confirm.sqlite");
    let canonical_cards = match args.deck_mode {
        ConfirmDeckMode::Canonical => Some(
            default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
                .map_err(|e| anyhow::anyhow!("canonical deck error: {e}"))?
                .0,
        ),
        ConfirmDeckMode::PerSeed => None,
    };

    let run_meta = capture_run_metadata_exact(
        format!(
            "lablife-solo-az confirm --manifest {} --deck-mode {} --games {}",
            manifest.manifest_id,
            args.deck_mode.as_str(),
            args.games
        ),
        &format!(
            "manifest={manifest_sha256};deck={};ns={};games={};jsd={jsd_seeds}",
            args.deck_mode.as_str(),
            args.seed_namespace,
            args.games
        ),
        None,
        Some(args.seed_namespace.clone()),
    );
    let run_id = format!("confirm-{}-{}", manifest.manifest_id, run_meta.run_id);
    let writer = SoloSqliteWriter::open(&db_path).await?;
    let notes = format!(
        "Confirmation run | manifest={} ({}) | deck_mode={} | ns={} | games={} | jsd={jsd_seeds}",
        manifest.manifest_id,
        &manifest_sha256[..12],
        args.deck_mode.as_str(),
        args.seed_namespace,
        args.games
    );
    writer
        .insert_run(&run_id, &run_meta, i64::from(args.games), &notes)
        .await?;

    let t0 = Instant::now();
    let identity_control = if args.skip_identity_control {
        None
    } else {
        let first = &manifest.entries[0];
        let ns = mode_confirm_namespace(&args.seed_namespace, first.config.archetype.key());
        let id_res = check_identity_control(
            &first.id,
            &first.config,
            canonical_cards.as_ref(),
            args.games.min(32),
            jsd_seeds.min(16),
            &ns,
            args.deck_mode,
        )?;
        if !id_res.passed {
            writer.close(true).await;
            anyhow::bail!(
                "identity no-op ablation control FAILED on `{}`: dW={} dProg={} JSD={}",
                id_res.entry_id,
                id_res.win_delta,
                id_res.progress_delta,
                id_res.policy_jsd
            );
        }
        Some(id_res)
    };

    let mut all_records = Vec::new();
    let mut per_seed_by_key: HashMap<(String, String), Vec<PerSeedRecord>> = HashMap::new();
    let mut entry_summaries = Vec::with_capacity(manifest.entries.len());

    let mut stopped_by_signal = false;
    for (idx, entry) in manifest.entries.iter().enumerate() {
        if stop_flag.load(Ordering::SeqCst) {
            stopped_by_signal = true;
            tracing::info!(
                completed = idx,
                total = manifest.entries.len(),
                "Shutdown requested during confirm; stopping cleanly"
            );
            break;
        }
        let ct0 = Instant::now();
        let cfg = &entry.config;
        let ns = mode_confirm_namespace(&args.seed_namespace, cfg.archetype.key());
        let base_ctx = TierEvalCtx {
            entry_id: &entry.id,
            cfg,
            canonical_cards: canonical_cards.as_ref(),
            tier: SoloAgentTier::Random,
            ablation_tag: None,
            games: args.games,
            ns: &ns,
            deck_mode: args.deck_mode,
        };
        let (rnd, r_rec) = eval_tier_with_records(base_ctx)?;
        let (grd, g_rec) = eval_tier_with_records(TierEvalCtx {
            tier: SoloAgentTier::Greedy,
            ..base_ctx
        })?;
        let (clb, c_rec) = eval_tier_with_records(TierEvalCtx {
            tier: SoloAgentTier::Ismcts32,
            ..base_ctx
        })?;
        let (exp, e_rec) = eval_tier_with_records(TierEvalCtx {
            tier: SoloAgentTier::Ismcts128,
            ..base_ctx
        })?;
        let (orc, o_rec) = eval_tier_with_records(TierEvalCtx {
            tier: SoloAgentTier::Oracle128,
            ..base_ctx
        })?;

        let mut tiers_map = HashMap::new();
        tiers_map.insert("rnd".to_owned(), to_tier_stats(&rnd, &r_rec));
        tiers_map.insert("grd".to_owned(), to_tier_stats(&grd, &g_rec));
        tiers_map.insert("clb32".to_owned(), to_tier_stats(&clb, &c_rec));
        tiers_map.insert("exp128".to_owned(), to_tier_stats(&exp, &e_rec));
        tiers_map.insert("orc128".to_owned(), to_tier_stats(&orc, &o_rec));

        per_seed_by_key.insert((entry.id.clone(), "clb32".to_owned()), c_rec.clone());
        per_seed_by_key.insert((entry.id.clone(), "exp128".to_owned()), e_rec.clone());
        all_records.extend(r_rec);
        all_records.extend(g_rec);
        all_records.extend(c_rec);
        all_records.extend(o_rec);

        let abls = signature_ablations_for(cfg);
        let mut signals = Vec::with_capacity(abls.len());
        let mut abl_rows = Vec::with_capacity(abls.len());
        let mut abl_summaries = Vec::with_capacity(abls.len());
        let config_id = cfg.config_id();

        for abl in abls {
            let (abl_ev, abl_rec) = eval_tier_with_records(TierEvalCtx {
                cfg: &abl.ablated,
                tier: SoloAgentTier::Ismcts128,
                ablation_tag: Some(abl.kind),
                ..base_ctx
            })?;
            let jsd =
                measure_confirm_jsd(cfg, &abl.ablated, canonical_cards.as_ref(), jsd_seeds, &ns)?;
            let wr_delta = exp.win_rate - abl_ev.win_rate;
            let prog_delta = exp.avg_progress_norm - abl_ev.avg_progress_norm;
            let (b_only, a_only) = discordant_counts(&e_rec, &abl_rec);
            let expected_sign = ablation_expected_sign(abl.kind);
            let signed_eff = f64::from(expected_sign) * f64::from(wr_delta);
            let aligned = (expected_sign != 0).then_some(signed_eff >= -0.02);

            abl_rows.push(SoloAblationRow {
                run_id: run_id.clone(),
                base_config_id: config_id.clone(),
                ablation_config_id: format!("{}#abl:{}", abl.ablated.config_id(), abl.kind),
                ablation_kind: abl.kind.to_owned(),
                win_rate_delta: f64::from(wr_delta),
                progress_delta: f64::from(prog_delta),
                policy_jsd: f64::from(jsd),
                num_seeds: i64::from(args.games),
            });
            signals.push(SoloAblationSignal {
                kind: abl.kind.to_owned(),
                win_delta: wr_delta,
                prog_delta,
                play_card_jsd: jsd,
            });
            abl_summaries.push(DirectionalAblationSummary {
                kind: abl.kind.to_owned(),
                expected_sign,
                win_delta_on_minus_off: f64::from(wr_delta),
                signed_effectiveness: signed_eff,
                progress_delta_on_minus_off: f64::from(prog_delta),
                policy_jsd: f64::from(jsd),
                outcome_seeds: args.games,
                jsd_seeds,
                base_only_wins: b_only,
                ablated_only_wins: a_only,
                discordance_rate: f64::from(b_only + a_only) / f64::from(args.games.max(1)),
                mcnemar_p_two_sided: mcnemar_exact_two_sided_p(b_only, a_only),
                aligned_with_expectation: aligned,
            });
            all_records.extend(abl_rec);
        }
        all_records.extend(e_rec);

        let score = compute_solo_score(&rnd, &grd, &clb, Some(&exp), Some(&orc), &signals);
        let bundle = evaluate_audience_bundle(
            cfg,
            &score,
            None,
            None,
            f64::from(clb.win_rate),
            f64::from(exp.avg_turns),
            f64::from(exp.pure_rotary_rate),
            f64::from(exp.stall_rotary_rate),
            args.base_mp_bgg,
            args.solo_voter_share,
        )?;
        let bundle_mn75 = evaluate_audience_bundle(
            cfg,
            &score,
            None,
            Some(75.0),
            f64::from(clb.win_rate),
            f64::from(exp.avg_turns),
            f64::from(exp.pure_rotary_rate),
            f64::from(exp.stall_rotary_rate),
            args.base_mp_bgg,
            args.solo_voter_share,
        )?;

        let eval_rows = vec![
            to_eval_row(&run_id, &rnd)?,
            to_eval_row(&run_id, &grd)?,
            to_eval_row(&run_id, &clb)?,
            to_eval_row(&run_id, &exp)?,
            to_eval_row(&run_id, &orc)?,
        ];
        writer
            .upsert_cell_atomic(
                &to_config_row(cfg)?,
                &eval_rows,
                &to_score_row(&run_id, &config_id, &score),
                &abl_rows,
            )
            .await?;

        println!(
            "  [CONF {:>2}/{}] {:<22} | S={:5.2} (MN75={:5.2}) | BGG={:.4} | W c/e/o={:.2}/{:.2}/{:.2} | abls={} | {:.1}s",
            idx + 1,
            manifest.entries.len(),
            entry.id,
            score.total,
            compute_mn_neutralized_total(&score),
            bundle.audience.solo_bgg,
            clb.win_rate,
            exp.win_rate,
            orc.win_rate,
            abl_summaries.len(),
            ct0.elapsed().as_secs_f32()
        );

        entry_summaries.push(ConfirmEntrySummary {
            entry_id: entry.id.clone(),
            group: entry.group.clone(),
            config_id,
            archetype: cfg.archetype.key().to_owned(),
            label: cfg.label.clone(),
            score_total: f64::from(score.total),
            score_mn_neutralized_75: compute_mn_neutralized_total(&score),
            sk: f64::from(score.sk),
            dr: f64::from(score.dr),
            tn: f64::from(score.tn),
            ae: f64::from(score.ae),
            sf: f64::from(score.sf),
            mn: f64::from(score.mn),
            solo_bgg: bundle.audience.solo_bgg,
            solo_bgg_mn75: bundle_mn75.audience.solo_bgg,
            pass_phase0: score.pass_phase0,
            tiers: tiers_map,
            ablations: abl_summaries,
        });
    }

    let is_complete = !stopped_by_signal && entry_summaries.len() == manifest.entries.len();
    write_jsonl_atomic(&args.out_dir.join("per_seed.jsonl"), &all_records)?;
    if !is_complete {
        let partial = ConfirmSummaryReport {
            complete: false,
            run_id,
            manifest_id: manifest.manifest_id,
            manifest_sha256,
            binary_sha256,
            git_sha: run_meta.git_sha,
            git_dirty: run_meta.git_dirty,
            host: run_meta.host,
            completed_at: None,
            deck_mode: args.deck_mode.as_str().to_owned(),
            seed_namespace: args.seed_namespace,
            games_per_tier: args.games,
            jsd_seeds,
            base_mp_bgg: args.base_mp_bgg,
            solo_voter_share: args.solo_voter_share,
            identity_control,
            entries: entry_summaries,
            contrasts: Vec::new(),
            unpaired_contrasts: Vec::new(),
        };
        let completed_count = partial.entries.len();
        write_json_atomic(&args.out_dir.join("summary.partial.json"), &partial, true)?;
        writer.close(true).await;
        anyhow::bail!(
            "confirm run incomplete ({completed_count}/{} entries); wrote summary.partial.json and refused to publish summary.json",
            manifest.entries.len()
        );
    }

    let (contrasts, unpaired_contrasts) = build_contrasts(
        &manifest.primary_contrasts,
        &per_seed_by_key,
        args.bootstrap_resamples,
    );
    let report = ConfirmSummaryReport {
        complete: true,
        run_id,
        manifest_id: manifest.manifest_id,
        manifest_sha256,
        binary_sha256,
        git_sha: run_meta.git_sha,
        git_dirty: run_meta.git_dirty,
        host: run_meta.host,
        completed_at: Some(Timestamp::now().to_string()),
        deck_mode: args.deck_mode.as_str().to_owned(),
        seed_namespace: args.seed_namespace,
        games_per_tier: args.games,
        jsd_seeds,
        base_mp_bgg: args.base_mp_bgg,
        solo_voter_share: args.solo_voter_share,
        identity_control,
        entries: entry_summaries,
        contrasts,
        unpaired_contrasts,
    };

    write_json_atomic(&args.out_dir.join("summary.json"), &report, true)?;
    writer.close(true).await;
    println!(
        "=== Confirm done in {:.1}s -> {} ===",
        t0.elapsed().as_secs_f32(),
        args.out_dir.display()
    );
    Ok(report)
}
