mod config;
mod gpu_step;

pub use config::{TrainConfig, load_fast_net_from_checkpoint, save_checkpoint};

use config::{RoundMetricsRecord, TrainingState, append_metrics_jsonl, load_league_checkpoints};
use gpu_step::{run_gpu_train_epoch, train_step};

use crate::eval::{evaluate_round_suite, measure_network_health};
use crate::model::{LabyrinthNet, LabyrinthNetConfig};
use crate::selfplay::{
    SelfPlayConfig, TrainingSample, load_replay_shards, run_expert_warmstart_batch,
    run_self_play_batch, save_replay_slice,
};
use crate::trainer_guards::{
    compute_round_warmup_steps, validate_fast_net_finite, validate_losses_finite,
};
use anyhow::{Context, Result, anyhow, bail};
use burn::grad_clipping::GradientClippingConfig;
use burn::module::Module;
use burn::optim::AdamWConfig;
use burn::prelude::*;
use lablife_ai::fast_net::FastNet;
use lablife_store::io::{atomic_write_bytes, atomic_write_json};
use rand::SeedableRng;
use rand::rngs::StdRng;
use rayon::prelude::*;
use std::collections::VecDeque;
use std::time::Instant;

pub fn run_training(cfg: &TrainConfig) -> Result<()> {
    std::fs::create_dir_all(&cfg.checkpoint_dir)
        .with_context(|| format!("create checkpoint dir {}", cfg.checkpoint_dir.display()))?;

    let state_path = cfg.checkpoint_dir.join("state.json");
    let run_meta_path = cfg.checkpoint_dir.join("run-metadata.json");
    let replay_path = cfg.checkpoint_dir.join("replay.bin");
    let metrics_path = cfg.checkpoint_dir.join("metrics.jsonl");
    let best_bpk = cfg.checkpoint_dir.join("best.bpk");
    let best_laz = cfg.checkpoint_dir.join("best.laz");

    let resumed = cfg.resume && state_path.exists();
    if !resumed || !run_meta_path.exists() {
        let seed_base = 42u64;
        let run_cfg_payload = serde_json::json!({
            "rounds": cfg.rounds,
            "maxRounds": cfg.max_rounds,
            "stopOnPlateau": cfg.stop_on_plateau,
            "plateauMinGainElo": cfg.plateau_min_gain_elo,
            "plateauPatience": cfg.plateau_patience,
            "resume": resumed,
            "gamesPerRound": cfg.games_per_round,
            "fastSims": cfg.fast_sims,
            "fullSims": cfg.full_sims,
            "fullProb": cfg.full_prob,
            "batchSize": cfg.batch_size,
            "trainStepsPerRound": cfg.train_steps_per_round,
            "replayCapacity": cfg.replay_capacity,
            "learningRate": cfg.learning_rate,
            "weightDecay": cfg.weight_decay,
            "evalSims": cfg.eval_sims,
            "evalGames": cfg.eval_games,
            "warmstartGames": cfg.warmstart_games,
            "warmstartSteps": cfg.warmstart_steps,
            "initCheckpoint": cfg.init_checkpoint.as_ref().map(|p| p.display().to_string()),
            "encoderHash": lablife_ai::encoder::MP_ENCODER_HASH.to_string(),
            "seed": seed_base,
        });
        let run_meta = lablife_store::io::RunMetadata::capture(
            "lablife-az train",
            &run_cfg_payload.to_string(),
            None,
            Some(seed_base.to_string()),
        );
        atomic_write_json(&run_meta_path, &run_meta, true)
            .with_context(|| format!("write {}", run_meta_path.display()))?;
    }

    let device = Device::default().autodiff();
    let net_cfg = LabyrinthNetConfig::new();
    let mut model = LabyrinthNet::new(&net_cfg, &device);
    let mut optim = AdamWConfig::new()
        .with_weight_decay(cfg.weight_decay)
        .with_grad_clipping(Some(GradientClippingConfig::Norm(1.0)))
        .init();

    let mut replay: VecDeque<TrainingSample> = VecDeque::with_capacity(cfg.replay_capacity);
    let mut tr_state = TrainingState {
        completed_round: 0,
        best_round: 0,
        best_combined_elo: f32::NEG_INFINITY,
        plateau_streak: 0,
        total_games_played: 0,
        total_samples_seen: 0,
    };

    let start_round = if resumed {
        let raw = std::fs::read_to_string(&state_path)
            .with_context(|| format!("read {}", state_path.display()))?;
        tr_state = serde_json::from_str(&raw)
            .with_context(|| format!("parse {}", state_path.display()))?;
        let latest_ckpt = cfg
            .checkpoint_dir
            .join(format!("round-{:02}.bpk", tr_state.completed_round));
        if !latest_ckpt.exists() {
            bail!("Resume requested but {} not found", latest_ckpt.display());
        }
        model = model
            .try_load_file(&latest_ckpt)
            .map_err(|e| anyhow!("load resume checkpoint {}: {e}", latest_ckpt.display()))?;
        match load_replay_shards(
            &cfg.checkpoint_dir,
            &replay_path,
            tr_state.completed_round,
            cfg.replay_capacity,
        ) {
            Ok(buf) if !buf.is_empty() => {
                println!(
                    "Resumed replay buffer: {} samples (rounds 1..={})",
                    buf.len(),
                    tr_state.completed_round
                );
                replay = buf;
            }
            Ok(_) => {}
            Err(e) => {
                println!("Warning: could not load replay shards ({e}); starting fresh buffer");
            }
        }
        println!(
            "=== Resuming Round {} (best: round-{:02} @ {:.0} Elo, total games: {}) ===",
            tr_state.completed_round + 1,
            tr_state.best_round,
            tr_state.best_combined_elo,
            tr_state.total_games_played
        );
        tr_state.completed_round + 1
    } else {
        let has_existing_run = state_path.exists()
            || std::fs::read_dir(&cfg.checkpoint_dir).is_ok_and(|mut it| {
                it.any(|e| {
                    e.is_ok_and(|d| {
                        let p = d.path();
                        p.file_name()
                            .and_then(|s| s.to_str())
                            .is_some_and(|n| n.starts_with("replay-r"))
                            && p.extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("lrb"))
                    })
                })
            });
        if has_existing_run {
            bail!(
                "Refusing to start a fresh training run in non-empty {} (found state.json or replay-r*.lrb). Pass --resume or choose a fresh --checkpoint-dir.",
                cfg.checkpoint_dir.display()
            );
        }
        // Fresh Round 0 initialization (supports both native Burn .bpk and cross-version .laz warm-start)!
        if let Some(ref init_path) = cfg.init_checkpoint {
            if matches!(
                init_path.extension().and_then(|e| e.to_str()),
                Some("laz" | "llnn")
            ) {
                println!(
                    "Warm-starting Round 00 Burn weights directly from {} (preserving all trained FiLM + widened action features)...",
                    init_path.display()
                );
                let bytes = std::fs::read(init_path).with_context(|| {
                    format!("read init LLNN/LAZ checkpoint {}", init_path.display())
                })?;
                let init_fast = FastNet::from_bytes(&bytes).map_err(|e| {
                    anyhow!(
                        "parse init LLNN/LAZ weights from {}: {e}",
                        init_path.display()
                    )
                })?;
                model = model.load_from_fast_net(&init_fast, &device);
            } else {
                println!(
                    "Initializing Round 00 weights from {} (fresh replay buffer)...",
                    init_path.display()
                );
                model = model
                    .try_load_file(init_path)
                    .map_err(|e| anyhow!("load init checkpoint {}: {e}", init_path.display()))?;
            }
        }
        let r0_path = cfg.checkpoint_dir.join("round-00.bpk");
        save_checkpoint(&model, &r0_path)?;

        // Optional supervised warm-start (default 0 = pure emergent Tabula Rasa)
        let mut rng_ws = StdRng::seed_from_u64(42);
        if cfg.warmstart_games > 0 {
            let ws_t0 = Instant::now();
            let ws = run_expert_warmstart_batch(cfg.warmstart_games, 0.35, 0.35)?;
            for s in ws.samples {
                if replay.len() >= cfg.replay_capacity {
                    replay.pop_front();
                }
                replay.push_back(s);
            }
            for step in 0..cfg.warmstart_steps {
                let lr = cfg.learning_rate
                    * (0.2 + 0.8 * (1.0 - (step as f64) / (cfg.warmstart_steps.max(1) as f64)));
                let (vl, pl, al) = train_step(
                    &mut model,
                    &mut optim,
                    &replay,
                    cfg.batch_size.min(replay.len()),
                    lr,
                    1.0,
                    &device,
                    &mut rng_ws,
                );
                validate_losses_finite(step + 1, vl, pl, al)
                    .map_err(|e| anyhow!("warmstart aborted: {e}"))?;
            }
            save_checkpoint(&model, &r0_path)?;
            println!(
                "Round 00 SL Warm-Start complete in {:.1}s ({} games)",
                ws_t0.elapsed().as_secs_f32(),
                ws.games
            );
        }

        // Evaluate Round 00 baseline so the Elo curve starts from true Round 0!
        let eval_t0 = Instant::now();
        let r0_fast = model.to_fast_net()?;
        let r0_eval = evaluate_round_suite(&r0_fast, None, cfg.eval_sims, cfg.eval_games)?;
        let eval_sec = eval_t0.elapsed().as_secs_f32();
        tr_state.best_round = 0;
        tr_state.best_combined_elo = r0_eval.combined_elo;
        save_checkpoint(&model, &best_bpk)?;
        validate_fast_net_finite(&r0_fast)
            .map_err(|e| anyhow!("Refusing to write non-finite best.laz: {e}"))?;
        atomic_write_bytes(&best_laz, &r0_fast.to_bytes())
            .with_context(|| format!("write {}", best_laz.display()))?;
        atomic_write_json(&state_path, &tr_state, true)
            .with_context(|| format!("write {}", state_path.display()))?;

        append_metrics_jsonl(
            &metrics_path,
            &RoundMetricsRecord {
                round: 0,
                games_this_round: 0,
                completed_games: 0,
                new_samples: 0,
                full_policy_samples: 0,
                replay_size: replay.len(),
                avg_turns: 0.0,
                sd_rate: 0.0,
                v_loss: 0.0,
                p_loss: 0.0,
                aux_loss: 0.0,
                lr: 0.0,
                sp_sec: 0.0,
                gpu_sec: 0.0,
                eval_sec,
                is_new_best: true,
                eval: r0_eval.clone(),
            },
        )?;

        println!(
            "Round 00 (Warm-start baseline) | Eval {:>4.1}s | Canon {:>4.0} (2P H:{:>3.0}% 4P H:{:>3.0}% 5P H:{:>3.0}%) | v13 OOD {:>4.0} (Op2:{:>3.0}% Card2:{:>3.0}% Phil3:{:>3.0}% Chm4:{:>3.0}% PM18-3:{:>3.0}% Tp5:{:>3.0}% Hand6:{:>3.0}%) | Comb {:>4.0} [BEST]",
            eval_sec,
            r0_eval.canon_elo,
            r0_eval.canon_2p_vs_hard * 100.0,
            r0_eval.canon_4p_vs_hard * 100.0,
            r0_eval.canon_5p_vs_hard * 100.0,
            r0_eval.ood_elo,
            r0_eval.ood_sub_a_2p_vs_hard * 100.0,
            r0_eval.ood_sub_b_2p_vs_hard * 100.0,
            r0_eval.ood_playmat_3p_vs_hard * 100.0,
            r0_eval.ood_sd_4p_vs_med * 100.0,
            r0_eval.ood_skyscraper_3p_vs_med * 100.0,
            r0_eval.ood_choice_adj_2p_vs_hard * 100.0,
            r0_eval.ood_avatar_3p_vs_hard * 100.0,
            r0_eval.combined_elo,
        );
        1
    };

    let target_end_round = if cfg.stop_on_plateau {
        cfg.max_rounds.max(cfg.rounds)
    } else {
        cfg.rounds
    };

    println!(
        "=== Burn 0.22.1 Metal/WGPU AlphaZero v13 (6x512 FiLM-ResNet + 4H Action-Attention + Metal GPU Batched Self-Play, ACTION_DIM=128) ===\n\
         Device: {:?} | Rounds: {}..={} (plateau stop: {}, patience: {}, min gain: +{:.0} Elo)\n\
         Self-Play: {} games/round | Batched FPU-PUCT Playout Cap: {} fast / {} full ({:.0}%) | Replay: {} | Batch: {} x {} steps\n\
         Checkpoints: {}",
        device,
        start_round,
        target_end_round,
        cfg.stop_on_plateau,
        cfg.plateau_patience,
        cfg.plateau_min_gain_elo,
        cfg.games_per_round,
        cfg.fast_sims,
        cfg.full_sims,
        cfg.full_prob * 100.0,
        cfg.replay_capacity,
        cfg.batch_size,
        cfg.train_steps_per_round,
        cfg.checkpoint_dir.display(),
    );

    let mut rng = StdRng::seed_from_u64(42 + start_round as u64 * 1009);
    let total_t0 = Instant::now();

    for round in start_round..=target_end_round {
        // Gentle search-budget ramp across rounds: faster exploration early, deeper tactics later
        let round_full_sims = if round <= 2 {
            (cfg.full_sims * 3 / 4).max(cfg.fast_sims)
        } else {
            cfg.full_sims
        };
        let sp_cfg = SelfPlayConfig {
            games_per_round: cfg.games_per_round,
            fast_sims: cfg.fast_sims,
            full_sims: round_full_sims,
            full_prob: cfg.full_prob,
            league_prob: if round >= 2 { 0.20 } else { 0.0 },
            ..SelfPlayConfig::default()
        };

        let league = if round >= 2 {
            load_league_checkpoints(&cfg.checkpoint_dir, round - 1, round)?
        } else {
            Vec::new()
        };

        // 1. Parallel Rayon Self-Play
        let sp_t0 = Instant::now();
        let fast_net = model.to_fast_net()?;
        let sp = run_self_play_batch(&fast_net, &league, round, &sp_cfg)?;
        let sp_sec = sp_t0.elapsed().as_secs_f32();
        let new_samples = sp.samples.len();

        // Pre-insertion out-of-sample validation (catches value memorization immediately!)
        let (val_v_loss, val_brier) = {
            let (vl_s, br_s, cnt) = {
                let probe_n = sp.samples.len().min(256);
                let stride = sp.samples.len().checked_div(probe_n).unwrap_or(1).max(1);
                let probes: Vec<&TrainingSample> =
                    sp.samples.iter().step_by(stride).take(probe_n).collect();
                probes
                    .par_iter()
                    .map(|s| {
                        let (ev, _, _) = fast_net.evaluate_with_logits(
                            &s.state_feat,
                            &s.action_feats,
                            s.player_count,
                        );
                        let mut ce = 0.0f32;
                        for p in 0..s.player_count {
                            ce -= s.ego_value_target[p] * ev[p].max(1e-6).ln();
                        }
                        let err = ev[0] - s.ego_value_target[0];
                        (ce, err * err, 1usize)
                    })
                    .reduce(
                        || (0.0f32, 0.0f32, 0usize),
                        |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2),
                    )
            };
            let d = cnt.max(1) as f32;
            (vl_s / d, br_s / d)
        };

        // Save ONLY this round's shard (~20k samples, ~30ms contiguous write) BEFORE moving into replay!
        let shard_path = cfg.checkpoint_dir.join(format!("replay-r{round:02}.lrb"));
        if let Err(e) = save_replay_slice(&sp.samples, &shard_path) {
            println!("Warning: failed saving {}: {e}", shard_path.display());
        }

        for sample in sp.samples {
            if replay.len() >= cfg.replay_capacity {
                replay.pop_front();
            }
            replay.push_back(sample);
        }
        tr_state.total_games_played += sp.games;
        tr_state.total_samples_seen += new_samples;

        // 2. Metal GPU Optimization with smooth cosine schedule across max_rounds (supports staged Gen-1 -> Gen-2!)
        let sched_end = cfg.max_rounds.max(target_end_round);
        let denom_r = (sched_end.saturating_sub(1)).max(1) as f64;
        let progress = (((round.saturating_sub(1)) as f64) / denom_r).clamp(0.0, 1.0);
        let lr = cfg.learning_rate
            * (0.12 + 0.88 * 0.5 * (1.0 + (std::f64::consts::PI * progress).cos()));

        let tr_t0 = Instant::now();
        // Scale optimization steps proportionally to replay buffer size (~1.25 passes on Round 1)
        // and apply linear LR warmup on Round 1 when warm-starting!
        let max_steps_for_buf = ((replay.len() / cfg.batch_size.max(1)) * 5 / 4).max(80);
        let steps_run = if replay.len() >= cfg.batch_size {
            cfg.train_steps_per_round.min(max_steps_for_buf)
        } else {
            (cfg.train_steps_per_round / 2).max(16)
        };
        let warmup_steps =
            compute_round_warmup_steps(round, start_round, resumed, cfg.init_checkpoint.is_some());

        let (avg_vl, avg_pl, avg_al) = run_gpu_train_epoch(
            &mut model,
            &mut optim,
            &replay,
            cfg.batch_size.min(replay.len()),
            steps_run,
            warmup_steps,
            lr,
            round == 1 && cfg.init_checkpoint.is_some(),
            &device,
            &mut rng,
        )?;
        validate_losses_finite(steps_run, avg_vl, avg_pl, avg_al)
            .map_err(|e| anyhow!("Round {round:02} aborted before checkpoint save: {e}"))?;
        let gpu_sec = tr_t0.elapsed().as_secs_f32();

        // Save round checkpoint immediately (crash-safe resumability; replay shard already persisted!)
        let round_ckpt = cfg.checkpoint_dir.join(format!("round-{round:02}.bpk"));
        save_checkpoint(&model, &round_ckpt)?;

        // 3. Export round LLNN immediately (for staged Gen-1 playtesting / early-abort screening) & evaluate
        let eval_t0 = Instant::now();
        let new_fast = model.to_fast_net()?;
        validate_fast_net_finite(&new_fast)
            .map_err(|e| anyhow!("Refusing to export non-finite round-{round:02}.laz: {e}"))?;
        let round_laz_bytes = new_fast.to_bytes();
        let round_laz = cfg.checkpoint_dir.join(format!("round-{round:02}.laz"));
        atomic_write_bytes(&round_laz, &round_laz_bytes)
            .with_context(|| format!("write {}", round_laz.display()))?;
        if round == 2 {
            let gen1_laz = cfg.checkpoint_dir.join("gen1.laz");
            atomic_write_bytes(&gen1_laz, &round_laz_bytes)
                .with_context(|| format!("write {}", gen1_laz.display()))?;
            println!(
                "  >>> Exported Staged Gen-1 model -> {}",
                gen1_laz.display()
            );
        }
        let (norm_ent, _max_p, v_spread) = measure_network_health(&new_fast)?;
        let prev_best_net = if best_bpk.exists() {
            Some(load_fast_net_from_checkpoint(&best_bpk)?)
        } else {
            None
        };
        let eval = evaluate_round_suite(
            &new_fast,
            prev_best_net.as_ref(),
            cfg.eval_sims,
            cfg.eval_games,
        )?;
        let eval_sec = eval_t0.elapsed().as_secs_f32();

        let elo_gain = eval.combined_elo - tr_state.best_combined_elo;
        let is_new_best = eval.combined_elo > tr_state.best_combined_elo;
        if is_new_best {
            tr_state.best_round = round;
            tr_state.best_combined_elo = eval.combined_elo;
            save_checkpoint(&model, &best_bpk)?;
            atomic_write_bytes(&best_laz, &round_laz_bytes)
                .with_context(|| format!("write {}", best_laz.display()))?;
        }
        if elo_gain >= cfg.plateau_min_gain_elo {
            tr_state.plateau_streak = 0;
        } else {
            tr_state.plateau_streak += 1;
        }
        tr_state.completed_round = round;
        atomic_write_json(&state_path, &tr_state, true)
            .with_context(|| format!("write {}", state_path.display()))?;

        append_metrics_jsonl(
            &metrics_path,
            &RoundMetricsRecord {
                round,
                games_this_round: sp.games,
                completed_games: sp.completed,
                new_samples,
                full_policy_samples: sp.full_policy_samples,
                replay_size: replay.len(),
                avg_turns: sp.avg_turns,
                sd_rate: sp.sd_rate,
                v_loss: avg_vl,
                p_loss: avg_pl,
                aux_loss: avg_al,
                lr,
                sp_sec,
                gpu_sec,
                eval_sec,
                is_new_best,
                eval: eval.clone(),
            },
        )?;

        let best_tag = if is_new_best { " [NEW BEST]" } else { "" };
        let prev_str = eval
            .vs_prev_best_2p
            .map_or_else(|| "  -- ".to_string(), |w| format!("{:>4.0}%", w * 100.0));

        println!(
            "Round {:>2}/{} | SP {:>5.1}s ({}g, {} smp, {:.1}t) | OOS (v:{:.3} br:{:.3}) | GPU {:>4.1}s ({}st v:{:.3} p:{:.3} aux:{:.3} lr:{:.1e} H:{:.2} |V|:{:.2}) | \
             Eval {:>4.1}s | Canon {:>4.0} (Prev:{}) | \
             v13 OOD {:>4.0} (Op2:{:>3.0}% Card2:{:>3.0}% Phil3:{:>3.0}% Chm4:{:>3.0}% PM18:{:>3.0}% Tp5:{:>3.0}% Hand6:{:>3.0}%) | Comb {:>4.0} (Δ{:>+4.0}) | tot {:>5.0}s{}",
            round,
            target_end_round,
            sp_sec,
            sp.completed,
            new_samples,
            sp.avg_turns,
            val_v_loss,
            val_brier,
            gpu_sec,
            steps_run,
            avg_vl,
            avg_pl,
            avg_al,
            lr,
            norm_ent,
            v_spread,
            eval_sec,
            eval.canon_elo,
            prev_str,
            eval.ood_elo,
            eval.ood_sub_a_2p_vs_hard * 100.0,
            eval.ood_sub_b_2p_vs_hard * 100.0,
            eval.ood_playmat_3p_vs_hard * 100.0,
            eval.ood_sd_4p_vs_med * 100.0,
            eval.ood_skyscraper_3p_vs_med * 100.0,
            eval.ood_choice_adj_2p_vs_hard * 100.0,
            eval.ood_avatar_3p_vs_hard * 100.0,
            eval.combined_elo,
            elo_gain,
            total_t0.elapsed().as_secs_f32(),
            best_tag,
        );

        if cfg.stop_on_plateau
            && round >= cfg.rounds
            && tr_state.plateau_streak >= cfg.plateau_patience
        {
            println!(
                "=== Convergence plateau reached at Round {} (streak {}/{}, best round-{:02} @ {:.0} Elo). Stopping! ===",
                round,
                tr_state.plateau_streak,
                cfg.plateau_patience,
                tr_state.best_round,
                tr_state.best_combined_elo,
            );
            break;
        }
    }
    Ok(())
}
