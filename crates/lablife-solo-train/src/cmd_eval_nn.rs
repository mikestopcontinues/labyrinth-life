use crate::cmd_sweep::{BaseEvalBundle, eval_tier_parallel};
use crate::matrix;
use crate::store;
use anyhow::{Context, Result};
use lablife_core::DeckGenerationConfig;
use lablife_lab::provenance::RunMetadata;
use lablife_rules::types::default_canonical_deck;
use lablife_solo::config::SoloConfig;
use lablife_solo_ai::{
    MAX_SOLO_TRUNK_BATCH, SoloAblationSignal, SoloAgentTier, SoloEvalSummary, SoloFastNet,
    SoloFastWorkspace, SoloGumbelConfig, compute_solo_score, encode_solo_rule_features,
    measure_identity_policy_jsd_seed_with_net, measure_paired_crn_policy_jsd_seed_with_net,
    play_solo_games_with_net_batched, reduce_jsd_samples, summarize_results,
};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub(crate) fn measure_identity_policy_jsd_with_net_parallel(
    cfg: &SoloConfig,
    cards: &Arc<[lablife_rules::types::CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    let rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(cfg));
    let per_seed: Result<Vec<(f32, u32)>, String> = (0..num_seeds)
        .into_par_iter()
        .map_init(SoloFastWorkspace::new, |ws, i| {
            measure_identity_policy_jsd_seed_with_net(
                cfg,
                cards,
                net,
                &rule_cache,
                ws,
                search_cfg,
                i,
                seed_prefix,
            )
        })
        .collect();
    Ok(reduce_jsd_samples(&per_seed?))
}

pub(crate) fn measure_paired_crn_policy_jsd_with_net_parallel(
    base: &SoloConfig,
    ablated: &SoloConfig,
    cards: &Arc<[lablife_rules::types::CardDef]>,
    net: &SoloFastNet,
    search_cfg: SoloGumbelConfig,
    num_seeds: u32,
    seed_prefix: &str,
) -> Result<f32, String> {
    let base_rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(base));
    let abl_rule_cache = net.prepare_rule_cache(&encode_solo_rule_features(ablated));
    let ablated_arc = Arc::new(ablated.clone());
    let per_seed: Result<Vec<(f32, u32)>, String> = (0..num_seeds)
        .into_par_iter()
        .map_init(SoloFastWorkspace::new, |ws, i| {
            measure_paired_crn_policy_jsd_seed_with_net(
                base,
                &ablated_arc,
                cards,
                net,
                &base_rule_cache,
                &abl_rule_cache,
                ws,
                search_cfg,
                i,
                seed_prefix,
            )
        })
        .collect();
    Ok(reduce_jsd_samples(&per_seed?))
}

#[allow(clippy::too_many_arguments)]
pub async fn run_eval_nn(
    model_path: PathBuf,
    db: PathBuf,
    threads: usize,
    games_per_tier: u32,
    az_sims: usize,
    run_prefix: String,
    matrix_name: String,
    stop_flag: &AtomicBool,
) -> Result<()> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .stack_size(8 * 1024 * 1024)
        .build_global()
        .context("configure rayon thread pool")?;

    let bytes = std::fs::read(&model_path)
        .with_context(|| format!("read LLNN model {}", model_path.display()))?;
    let net = SoloFastNet::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("decode LLNN {}: {e}", model_path.display()))?;
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;

    let (cfgs, abls) = match matrix_name.as_str() {
        "wave5" => matrix::build_wave5_matrix(),
        "wave55" => matrix::build_wave55_matrix(),
        "wave5-final" => matrix::build_wave5_final_matrix(),
        other => anyhow::bail!(
            "unknown solo matrix '{other}'; expected one of: wave5, wave55, wave5-final"
        ),
    };

    let run_meta = RunMetadata::capture(
        format!("lablife-solo-az eval-nn --matrix {matrix_name}"),
        &format!(
            "model={};matrix={matrix_name};games={games_per_tier};az_sims={az_sims}",
            model_path.display()
        ),
        None,
        Some("p2".to_owned()),
    );
    let run_id = format!("{run_prefix}-{}", run_meta.run_id);
    let pool = store::open_solo_db(&db).await?;
    let notes = format!(
        "Phase-2 Neural Eval ({}) | pol (0 sims) + az ({az_sims} sims) + Rnd/Grd/Clb32 + 120-card CRN ablations",
        model_path.display()
    );
    store::insert_run(
        &pool,
        &run_id,
        &run_meta.started_at,
        &run_meta.git_sha,
        &run_meta.host,
        i64::from(games_per_tier),
        &notes,
    )
    .await?;

    let t0 = Instant::now();
    tracing::info!(
        run_id = %run_id,
        git_sha = %run_meta.git_sha,
        host = %run_meta.host,
        model = %model_path.display(),
        configs = cfgs.len(),
        ablations = abls.len(),
        db = %db.display(),
        "Starting Labyrinth Solo Phase-2 Neural Eval"
    );
    println!(
        "=== Labyrinth Solo Phase-2 Neural Eval | run_id={run_id} | git={} | model={} | configs={} | ablations={} | games={games_per_tier} | az_sims={az_sims} ===",
        run_meta.git_sha,
        model_path.display(),
        cfgs.len(),
        abls.len()
    );

    let eval_net_tier = |cfg: &SoloConfig,
                         tier: SoloAgentTier,
                         search_cfg: SoloGumbelConfig,
                         n_games: u32|
     -> Result<SoloEvalSummary> {
        let jobs: Vec<(String, u64)> = (0..n_games)
            .map(|i| {
                let seed = format!("p2:{i}");
                let act_seed = 0x717C_C1B7_2722_0A95u64
                    .wrapping_add(u64::from(i).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                    .wrapping_add(u64::from(search_cfg.sims as u32));
                (seed, act_seed)
            })
            .collect();
        let chunk_sz = (n_games as usize)
            .div_ceil(rayon::current_num_threads().max(1))
            .clamp(1, MAX_SOLO_TRUNK_BATCH);
        let chunks: Vec<&[(String, u64)]> = jobs.chunks(chunk_sz).collect();
        let nested: Result<Vec<Vec<_>>, String> = chunks
            .into_par_iter()
            .map(|chunk| play_solo_games_with_net_batched(chunk, cfg, &cards, &net, search_cfg))
            .collect();
        let results: Vec<_> = nested
            .map_err(|e| anyhow::anyhow!("nn eval error on {}: {e}", cfg.label))?
            .into_iter()
            .flatten()
            .collect();
        Ok(summarize_results(cfg, tier, &results))
    };

    let orc_games = (games_per_tier / 2).max(24).min(games_per_tier);
    let mut base_evals: HashMap<String, BaseEvalBundle> = HashMap::new();
    for (idx, cfg) in cfgs.iter().enumerate() {
        if stop_flag.load(Ordering::SeqCst) {
            tracing::info!(
                completed_configs = idx,
                total_configs = cfgs.len(),
                "Shutdown signal received during eval-nn; checkpointing SQLite WAL cleanly."
            );
            break;
        }
        let ct0 = Instant::now();
        store::upsert_config(&pool, cfg).await?;
        let rnd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Random, games_per_tier, "p2")?;
        let grd = eval_tier_parallel(cfg, &cards, SoloAgentTier::Greedy, games_per_tier, "p2")?;
        let clb = eval_tier_parallel(cfg, &cards, SoloAgentTier::Ismcts32, games_per_tier, "p2")?;
        let pol = eval_net_tier(
            cfg,
            SoloAgentTier::NeuralPolicy,
            SoloGumbelConfig::policy_only(),
            games_per_tier,
        )?;
        let mut az = eval_net_tier(
            cfg,
            SoloAgentTier::AlphaZero,
            SoloGumbelConfig::eval_az(az_sims),
            games_per_tier,
        )?;
        let az_orc = eval_net_tier(
            cfg,
            SoloAgentTier::AlphaZeroOracle,
            SoloGumbelConfig::eval_az_oracle(az_sims),
            orc_games,
        )?;

        let has_persona = cfg.archetype.has_persona();
        let id_jsd = if has_persona {
            let v = measure_identity_policy_jsd_with_net_parallel(
                cfg,
                &cards,
                &net,
                SoloGumbelConfig::eval_az(32),
                24,
                "p2-id",
            )
            .map_err(|e| anyhow::anyhow!("nn identity JSD error on {}: {e}", cfg.label))?;
            az.mode_metrics
                .insert("identity_policy_jsd".into(), f64::from(v));
            Some(v)
        } else {
            None
        };

        store::insert_eval(&pool, &run_id, &rnd).await?;
        store::insert_eval(&pool, &run_id, &grd).await?;
        store::insert_eval(&pool, &run_id, &clb).await?;
        store::insert_eval(&pool, &run_id, &pol).await?;
        store::insert_eval(&pool, &run_id, &az).await?;
        store::insert_eval(&pool, &run_id, &az_orc).await?;

        let score = compute_solo_score(&rnd, &grd, &clb, Some(&az), Some(&az_orc), &[]);
        store::insert_score(&pool, &run_id, &cfg.config_id(), &score).await?;

        let id_str = id_jsd.map_or_else(String::new, |v| format!(" idJSD={v:.3}"));
        println!(
            "[{:>2}/{}] {:<40} | W(c32/pol/az/orc)={:>3.0}/{:>3.0}/{:>3.0}/{:>3.0}% | stall={:>2.0}% | CC={:>2.0}% | T={:>4.1} | Solo={:>5.1}{} | {:.1}s",
            idx + 1,
            cfgs.len(),
            cfg.label,
            clb.win_rate * 100.0,
            pol.win_rate * 100.0,
            az.win_rate * 100.0,
            az_orc.win_rate * 100.0,
            az.stall_rotary_rate * 100.0,
            az.charm_cmd_pick_rate * 100.0,
            az.avg_turns,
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
                exp: Some(az),
                orc: Some(az_orc),
            },
        );
    }

    let mut signals_by_label: HashMap<String, Vec<SoloAblationSignal>> = HashMap::new();
    for (ai, abl) in abls.iter().enumerate() {
        if stop_flag.load(Ordering::SeqCst) {
            tracing::info!(
                completed_ablations = ai,
                total_ablations = abls.len(),
                "Shutdown signal received during eval-nn ablations; checkpointing SQLite WAL cleanly."
            );
            break;
        }
        let ct0 = Instant::now();
        store::upsert_config(&pool, &abl.ablated).await?;
        let abl_eval = eval_net_tier(
            &abl.ablated,
            SoloAgentTier::AlphaZero,
            SoloGumbelConfig::eval_az(az_sims),
            games_per_tier,
        )?;
        store::insert_eval(&pool, &run_id, &abl_eval).await?;

        if let Some(bundle) = base_evals.get(&abl.base_label)
            && let Some(ref base_az) = bundle.exp
        {
            let win_delta = base_az.win_rate - abl_eval.win_rate;
            let prog_delta = base_az.avg_progress_norm - abl_eval.avg_progress_norm;
            let jsd = measure_paired_crn_policy_jsd_with_net_parallel(
                &bundle.cfg,
                &abl.ablated,
                &cards,
                &net,
                SoloGumbelConfig::eval_az(32),
                24,
                "p2-jsd",
            )
            .map_err(|e| anyhow::anyhow!("nn JSD error on {}: {e}", abl.ablated.label))?;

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
                    prog_delta,
                    play_card_jsd: jsd,
                });

            println!(
                "  [NN-ABL {:>2}/{}] {:<44} | dW={:>+5.1}pp | dP={:>+5.2} | JSD={:.3} | {:.1}s",
                ai + 1,
                abls.len(),
                abl.ablated.label,
                win_delta * 100.0,
                prog_delta,
                jsd,
                ct0.elapsed().as_secs_f32()
            );
        }
    }

    let mut ranked = Vec::new();
    for (lbl, b) in &base_evals {
        let sigs = signals_by_label.get(lbl).map_or(&[][..], Vec::as_slice);
        let score = compute_solo_score(
            &b.rnd,
            &b.grd,
            &b.clb,
            b.exp.as_ref(),
            b.orc.as_ref(),
            sigs,
        );
        if !sigs.is_empty() {
            store::insert_score(&pool, &run_id, &b.cfg.config_id(), &score).await?;
        }
        ranked.push((lbl.clone(), score, b));
    }
    ranked.sort_by(|a, b| b.1.total.total_cmp(&a.1.total));
    if !ranked.is_empty() {
        println!("\n=== Final Neural SoloScore v2 Leaderboard ===");
        for (lbl, sc, b) in &ranked {
            let best = b.exp.as_ref().unwrap_or(&b.clb);
            let gap = (best.win_rate - b.clb.win_rate) * 100.0;
            let orc_w = b.orc.as_ref().map_or(0.0, |o| o.win_rate * 100.0);
            println!(
                "  {:<40} | Solo={:>5.1} (SK={:>4.0} DR={:>4.0} TN={:>4.0} AE={:>4.0} SF={:>4.0} MN={:>4.0}) | Clb={:>4.1}%->AZ={:>4.1}% ({:>+5.1}pp) Orc={:>4.1}% | T={:>4.1} CC={:>2.0}%",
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
        "=== Neural Eval Done in {:.1}s -> {} ===",
        t0.elapsed().as_secs_f32(),
        db.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_solo::config::CharmCommandTreatment;
    use lablife_solo_ai::{
        measure_identity_policy_jsd_with_net, measure_paired_crn_policy_jsd_with_net,
    };

    #[test]
    fn parallel_neural_jsd_matches_sequential_bit_for_bit() {
        let (cards, _) =
            default_canonical_deck("solo-jsd-par-nn", DeckGenerationConfig::default())
                .expect("deck");
        let net = SoloFastNet::deterministic_random(2026);
        let search_cfg = SoloGumbelConfig::eval_az(8);

        let mut base = SoloConfig::usurpers_wake_baseline();
        let mut ablated = base.clone();
        ablated.common.charm_command = CharmCommandTreatment::DeadCharmCommand;

        let seq_paired = measure_paired_crn_policy_jsd_with_net(
            &base,
            &ablated,
            &cards,
            &net,
            search_cfg,
            6,
            "par-nn-paired",
        )
        .expect("seq paired nn jsd");
        let par_paired = measure_paired_crn_policy_jsd_with_net_parallel(
            &base,
            &ablated,
            &cards,
            &net,
            search_cfg,
            6,
            "par-nn-paired",
        )
        .expect("par paired nn jsd");
        assert_eq!(
            par_paired.to_bits(),
            seq_paired.to_bits(),
            "parallel paired neural JSD {par_paired} diverged from sequential {seq_paired}"
        );

        base.label = "id-jsd-parity".into();
        let seq_id =
            measure_identity_policy_jsd_with_net(&base, &cards, &net, search_cfg, 6, "par-nn-id")
                .expect("seq id nn jsd");
        let par_id = measure_identity_policy_jsd_with_net_parallel(
            &base,
            &cards,
            &net,
            search_cfg,
            6,
            "par-nn-id",
        )
        .expect("par id nn jsd");
        assert_eq!(
            par_id.to_bits(),
            seq_id.to_bits(),
            "parallel identity neural JSD {par_id} diverged from sequential {seq_id}"
        );
    }
}
