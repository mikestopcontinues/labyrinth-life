use crate::matrix;
use crate::provenance::capture_run_metadata_exact;
use crate::rng_seed::{SoloRngPurpose, derive_solo_action_seed};
use crate::store;
use anyhow::{Context, Result};
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::{CardDef, default_canonical_deck};
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{
    SoloAblationSignal, SoloAgentConfig, SoloAgentTier, SoloEvalSummary, SoloGameResult,
    compute_solo_score, measure_identity_policy_jsd_seed, measure_paired_crn_policy_jsd_seed,
    paired_win_delta_se, play_solo_game, reduce_jsd_samples, summarize_results,
};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub(crate) fn measure_identity_policy_jsd_parallel(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    let per_seed: Result<Vec<(f32, u32)>, _> = (0..num_seeds)
        .into_par_iter()
        .map(|i| measure_identity_policy_jsd_seed(cfg, cards, agent, i, seed_prefix))
        .collect();
    Ok(reduce_jsd_samples(&per_seed?))
}

pub(crate) fn measure_paired_crn_policy_jsd_parallel(
    base: &SoloConfig,
    ablated: &SoloConfig,
    cards: &Arc<[CardDef]>,
    agent: SoloAgentConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    let ablated_arc = Arc::new(ablated.clone());
    let per_seed: Result<Vec<(f32, u32)>, _> = (0..num_seeds)
        .into_par_iter()
        .map(|i| {
            measure_paired_crn_policy_jsd_seed(base, &ablated_arc, cards, agent, i, seed_prefix)
        })
        .collect();
    Ok(reduce_jsd_samples(&per_seed?))
}

pub(crate) struct BaseEvalBundle {
    pub cfg: SoloConfig,
    pub rnd: SoloEvalSummary,
    pub grd: SoloEvalSummary,
    pub clb: SoloEvalSummary,
    pub exp: Option<SoloEvalSummary>,
    pub orc: Option<SoloEvalSummary>,
    pub primary_results: Vec<SoloGameResult>,
}

pub(crate) fn eval_tier_parallel_raw(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    tier: SoloAgentTier,
    games: u32,
    run_seed: &str,
) -> Result<(SoloEvalSummary, Vec<SoloGameResult>)> {
    let agent = SoloAgentConfig::for_tier(tier);
    let results: Result<Vec<_>, _> = (0..games)
        .into_par_iter()
        .map(|i| {
            let seed = format!("{run_seed}:{i}");
            let act_seed =
                derive_solo_action_seed(run_seed, i, SoloRngPurpose::GameAction, tier.as_str());
            play_solo_game(&seed, cfg.clone(), cards.clone(), agent, act_seed)
        })
        .collect();
    let results = results.map_err(|e| anyhow::anyhow!("eval error on {}: {e}", cfg.label))?;
    let summary = summarize_results(cfg, tier, &results);
    Ok((summary, results))
}

pub(crate) fn eval_tier_parallel(
    cfg: &SoloConfig,
    cards: &Arc<[CardDef]>,
    tier: SoloAgentTier,
    games: u32,
    run_seed: &str,
) -> Result<SoloEvalSummary> {
    Ok(eval_tier_parallel_raw(cfg, cards, tier, games, run_seed)?.0)
}

#[allow(clippy::too_many_arguments)]
pub async fn run_sweep_command(
    db: PathBuf,
    threads: usize,
    games_per_tier: u32,
    include_exp128: bool,
    include_oracle128: bool,
    run_prefix: String,
    matrix_name: &str,
    stop_flag: &AtomicBool,
) -> Result<()> {
    let (cfgs, ablations, notes) = match matrix_name {
        "wave5" => {
            let (c, a) = matrix::build_wave5_matrix();
            (
                c,
                a,
                "Wave-5 8.00+ Unified BGG CRN screen (21 cells: Progressive Panorama+Diva, S3+S2/S5 Bank-Time Stalker Stun, R4 Burn-2 Moat-Pause, O3 5/3 Zero-Death + O5 Bank-Time Muse + 21 #dead-cc + 5 signature ablations)",
            )
        }
        "wave55" => {
            let (c, a) = matrix::build_wave55_matrix();
            (
                c,
                a,
                "Wave-5.5 Targeted Centering CRN screen (7 cells + 13 ablations: Twin Sightline O5 Muse + Zero-Death Burn-2 d29/d30/d31 & Shadow Hunt S5 1-Visit t11/t12 + Cozy R1 t9-l4)",
            )
        }
        "wave5-final" => {
            let (c, a) = matrix::build_wave5_final_matrix();
            (
                c,
                a,
                "Wave-5/5.5 Final Crowned Champions & 3-Rung Ladders (16 cells + 21 CRN ablations)",
            )
        }
        other => anyhow::bail!(
            "unknown solo matrix '{other}'; expected one of: wave5, wave55, wave5-final"
        ),
    };

    run_sweep(
        db,
        threads,
        games_per_tier,
        include_exp128,
        include_oracle128,
        run_prefix,
        matrix_name,
        cfgs,
        ablations,
        notes,
        stop_flag,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_sweep(
    db: PathBuf,
    threads: usize,
    games_per_tier: u32,
    include_exp128: bool,
    include_oracle128: bool,
    run_prefix: String,
    matrix_name: &str,
    matrix: Vec<SoloConfig>,
    ablations: Vec<matrix::AblationPair>,
    notes: &str,
    stop_flag: &AtomicBool,
) -> Result<()> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .stack_size(8 * 1024 * 1024)
        .build_global()
        .context("configure rayon thread pool")?;

    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    for cfg in &matrix {
        cfg.validate()
            .map_err(|e| anyhow::anyhow!("invalid config {}: {e}", cfg.label))?;
    }
    for abl in &ablations {
        abl.ablated
            .validate()
            .map_err(|e| anyhow::anyhow!("invalid ablation {}: {e}", abl.ablated.label))?;
    }

    let run_meta = capture_run_metadata_exact(
        format!("lablife-solo-az sweep --matrix {matrix_name}"),
        &format!(
            "matrix={matrix_name};games={games_per_tier};exp128={include_exp128};orc128={include_oracle128}"
        ),
        None,
        Some("p15".to_owned()),
    );
    let run_id = format!("{run_prefix}-{}", run_meta.run_id);
    let pool = store::open_solo_db(&db).await?;
    store::insert_run(&pool, &run_id, &run_meta, i64::from(games_per_tier), notes).await?;

    let t0 = Instant::now();
    tracing::info!(
        run_id = %run_id,
        git_sha = %run_meta.git_sha,
        host = %run_meta.host,
        configs = matrix.len(),
        ablations = ablations.len(),
        db = %db.display(),
        "Starting Labyrinth Solo Sweep"
    );
    println!(
        "=== Labyrinth Solo Sweep | run_id={run_id} | git={} | configs={} | ablations={} | games/tier={games_per_tier} | threads={threads} | exp128={include_exp128} | orc128={include_oracle128} ===",
        run_meta.git_sha,
        matrix.len(),
        ablations.len()
    );

    let mut base_evals: HashMap<String, BaseEvalBundle> = HashMap::new();
    let mut stopped_by_signal = false;

    for (idx, cfg) in matrix.iter().enumerate() {
        if stop_flag.load(Ordering::SeqCst) {
            stopped_by_signal = true;
            tracing::info!(
                completed_configs = idx,
                total_configs = matrix.len(),
                "Shutdown signal received during sweep; checkpointing SQLite WAL cleanly."
            );
            break;
        }
        let ct0 = Instant::now();
        store::upsert_config(&pool, cfg).await?;

        let rnd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Random, games_per_tier, "p15")?;
        let grd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Greedy, games_per_tier, "p15")?;
        let (mut clb, clb_results) =
            eval_tier_parallel_raw(cfg, &cards, SoloAgentTier::Ismcts32, games_per_tier, "p15")?;
        let (mut exp, exp_results) = if include_exp128 {
            let (s, r) = eval_tier_parallel_raw(
                cfg,
                &cards,
                SoloAgentTier::Ismcts128,
                games_per_tier,
                "p15",
            )?;
            (Some(s), Some(r))
        } else {
            (None, None)
        };
        let orc = if include_oracle128 {
            Some(eval_tier_parallel(
                cfg,
                &cards,
                SoloAgentTier::Oracle128,
                (games_per_tier / 2).max(16),
                "p15",
            )?)
        } else {
            None
        };

        let has_persona = cfg.archetype.has_persona();
        let id_jsd = if has_persona {
            let v = measure_identity_policy_jsd_parallel(
                cfg,
                &cards,
                SoloAgentConfig::for_tier(SoloAgentTier::Ismcts128),
                24,
                "w2-id",
            )
            .map_err(|e| anyhow::anyhow!("identity JSD error on {}: {e}", cfg.label))?;
            if let Some(ref mut e) = exp {
                e.mode_metrics
                    .insert("identity_policy_jsd".into(), f64::from(v));
            } else {
                clb.mode_metrics
                    .insert("identity_policy_jsd".into(), f64::from(v));
            }
            Some(v)
        } else {
            None
        };

        store::insert_eval(&pool, &run_id, &rnd).await?;
        store::insert_eval(&pool, &run_id, &grd).await?;
        store::insert_eval(&pool, &run_id, &clb).await?;
        if let Some(ref e) = exp {
            store::insert_eval(&pool, &run_id, e).await?;
        }
        if let Some(ref o) = orc {
            store::insert_eval(&pool, &run_id, o).await?;
        }

        let best = exp.as_ref().unwrap_or(&clb);
        let score = compute_solo_score(&rnd, &grd, &clb, exp.as_ref(), orc.as_ref(), &[]);
        store::insert_score(&pool, &run_id, &cfg.config_id(), &score).await?;

        let vlap = best
            .mode_metrics
            .get("victory_lap_frac")
            .copied()
            .unwrap_or(0.0)
            * 100.0;
        let id_str = id_jsd.map_or_else(String::new, |v| format!(" idJSD={v:.3}"));
        println!(
            "[{:>2}/{}] {:<36} | W(r/g/c/e/o)={:>2.0}/{:>2.0}/{:>3.0}/{:>3.0}/{:>3.0}% | stall={:>2.0}% vlap={:>2.0}% | CC={:>2.0}% | T={:>4.1} | Solo={:>5.1}{} | {:.1}s",
            idx + 1,
            matrix.len(),
            cfg.label,
            rnd.win_rate * 100.0,
            grd.win_rate * 100.0,
            clb.win_rate * 100.0,
            exp.as_ref().map_or(-1.0, |e| e.win_rate * 100.0),
            orc.as_ref().map_or(-1.0, |o| o.win_rate * 100.0),
            best.stall_rotary_rate * 100.0,
            vlap,
            best.charm_cmd_pick_rate * 100.0,
            best.avg_turns,
            score.total,
            id_str,
            ct0.elapsed().as_secs_f32()
        );

        base_evals.insert(
            cfg.label.clone(),
            BaseEvalBundle {
                cfg: cfg.clone(),
                rnd,
                grd,
                clb,
                exp,
                orc,
                primary_results: exp_results.unwrap_or(clb_results),
            },
        );
    }

    let mut signals_by_label: HashMap<String, Vec<SoloAblationSignal>> = HashMap::new();
    let mut completed_ablations = 0usize;
    for (ai, abl) in ablations.iter().enumerate() {
        if stop_flag.load(Ordering::SeqCst) {
            stopped_by_signal = true;
            tracing::info!(
                completed_ablations = ai,
                total_ablations = ablations.len(),
                "Shutdown signal received during sweep ablations; checkpointing SQLite WAL cleanly."
            );
            break;
        }
        let ct0 = Instant::now();
        store::upsert_config(&pool, &abl.ablated).await?;
        let eval_tier = if include_exp128 {
            SoloAgentTier::Ismcts128
        } else {
            SoloAgentTier::Ismcts32
        };
        let (abl_eval, abl_results) =
            eval_tier_parallel_raw(&abl.ablated, &cards, eval_tier, games_per_tier, "p15")?;
        store::insert_eval(&pool, &run_id, &abl_eval).await?;

        if let Some(bundle) = base_evals.get(&abl.base_label) {
            let base_ref = bundle.exp.as_ref().unwrap_or(&bundle.clb);
            let win_delta = base_ref.win_rate - abl_eval.win_rate;
            let win_delta_se = paired_win_delta_se(&bundle.primary_results, &abl_results);
            let prog_delta = base_ref.avg_progress_norm - abl_eval.avg_progress_norm;
            let jsd = measure_paired_crn_policy_jsd_parallel(
                &bundle.cfg,
                &abl.ablated,
                &cards,
                SoloAgentConfig::for_tier(SoloAgentTier::Ismcts128),
                24,
                "p15-jsd",
            )
            .map_err(|e| anyhow::anyhow!("JSD error on {}: {e}", abl.ablated.label))?;

            store::insert_ablation(
                &pool,
                &run_id,
                &bundle.cfg.config_id(),
                &abl.ablated.config_id(),
                &abl.kind,
                win_delta,
                prog_delta,
                jsd,
                games_per_tier,
            )
            .await?;

            signals_by_label
                .entry(abl.base_label.clone())
                .or_default()
                .push(SoloAblationSignal {
                    kind: abl.kind.clone(),
                    win_delta,
                    win_delta_se,
                    prog_delta,
                    play_card_jsd: jsd,
                });

            println!(
                "  [ABL {:>2}/{}] {:<44} | dW={:>+5.1}pp | dP={:>+5.2} | JSD={:.3} | {:.1}s",
                ai + 1,
                ablations.len(),
                abl.ablated.label,
                win_delta * 100.0,
                prog_delta,
                jsd,
                ct0.elapsed().as_secs_f32()
            );
        }
        completed_ablations += 1;
    }

    let is_complete = !stopped_by_signal
        && base_evals.len() == matrix.len()
        && completed_ablations == ablations.len();
    if !is_complete {
        store::checkpoint_and_close(pool).await?;
        anyhow::bail!(
            "sweep incomplete ({}/{} configs, {}/{} ablations); checkpointed partial DB without printing final leaderboard",
            base_evals.len(),
            matrix.len(),
            completed_ablations,
            ablations.len()
        );
    }

    let mut ranked = Vec::new();
    for (lbl, b) in &base_evals {
        let sigs = signals_by_label.get(lbl).map_or(&[][..], Vec::as_slice);
        let score =
            compute_solo_score(&b.rnd, &b.grd, &b.clb, b.exp.as_ref(), b.orc.as_ref(), sigs);
        if !sigs.is_empty() {
            store::insert_score(&pool, &run_id, &b.cfg.config_id(), &score).await?;
        }
        ranked.push((lbl.clone(), score, b));
    }
    ranked.sort_by(|a, b| b.1.total.total_cmp(&a.1.total));
    if !ranked.is_empty() {
        println!("\n=== Final Audited SoloScore v2 Leaderboard ===");
        for (lbl, sc, b) in &ranked {
            let best = b.exp.as_ref().unwrap_or(&b.clb);
            let gap = (best.win_rate - b.clb.win_rate) * 100.0;
            let orc_w = b.orc.as_ref().map_or(0.0, |o| o.win_rate * 100.0);
            println!(
                "  {:<36} | Solo={:>5.1} (SK={:>4.0} DR={:>4.0} TN={:>4.0} AE={:>4.0} SF={:>4.0} MN={:>4.0}) | Clb={:>4.1}%->Exp={:>4.1}% ({:>+5.1}pp) Orc={:>4.1}% | T={:>4.1} CC={:>2.0}%",
                lbl,
                sc.total,
                sc.sk,
                sc.dr,
                sc.tn,
                sc.ae,
                sc.sf,
                sc.mn,
                b.clb.win_rate * 100.0,
                best.win_rate * 100.0,
                gap,
                orc_w,
                best.avg_turns,
                best.charm_cmd_pick_rate * 100.0,
            );
        }
    }

    store::checkpoint_and_close(pool).await?;
    println!(
        "=== Done in {:.1}s -> {} ===",
        t0.elapsed().as_secs_f32(),
        db.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_solo::config::CharmCommandTreatment;
    use lablife_solo_ai::{measure_identity_policy_jsd, measure_paired_crn_policy_jsd};

    #[test]
    fn parallel_heuristic_jsd_matches_sequential_bit_for_bit() {
        let (cards, _) =
            default_canonical_deck("solo-jsd-par-heur", DeckGenerationConfig::default())
                .expect("deck");
        let agent = SoloAgentConfig::for_tier(SoloAgentTier::Ismcts32);

        let base = SoloConfig::usurpers_wake_baseline();
        let mut ablated = base.clone();
        ablated.common.charm_command = CharmCommandTreatment::DeadCharmCommand;

        let seq_paired =
            measure_paired_crn_policy_jsd(&base, &ablated, &cards, agent, 6, "par-h-paired")
                .expect("seq paired heur jsd");
        let par_paired = measure_paired_crn_policy_jsd_parallel(
            &base,
            &ablated,
            &cards,
            agent,
            6,
            "par-h-paired",
        )
        .expect("par paired heur jsd");
        assert_eq!(
            par_paired.to_bits(),
            seq_paired.to_bits(),
            "parallel paired heuristic JSD {par_paired} diverged from sequential {seq_paired}"
        );

        let seq_id = measure_identity_policy_jsd(&base, &cards, agent, 6, "par-h-id")
            .expect("seq id heur jsd");
        let par_id = measure_identity_policy_jsd_parallel(&base, &cards, agent, 6, "par-h-id")
            .expect("par id heur jsd");
        assert_eq!(
            par_id.to_bits(),
            seq_id.to_bits(),
            "parallel identity heuristic JSD {par_id} diverged from sequential {seq_id}"
        );
    }
}
