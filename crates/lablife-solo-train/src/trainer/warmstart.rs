use super::eval_gate::{evaluate_four_archetypes, evaluate_heldout_gate, print_arch_line};
use super::gpu_step::run_gpu_train_epoch;
use super::{SoloTrainConfig, SoloTrainingState, save_bpk_atomic, write_llnn_atomic};
use crate::nn_model::SoloNet;
use crate::selfplay::{
    SOLO_V7_ARCHETYPE_COUNT, SoloTrainingSample, load_solo_replay_shards,
    run_warmstart_ismcts128_batch, save_solo_replay_shard,
};
use anyhow::{Context, Result};
use burn::optim::ModuleOptimizer;
use burn::prelude::*;
use lablife_lab::atomic_io::atomic_write_json;
use rand::rngs::StdRng;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[allow(clippy::too_many_arguments)]
pub(super) fn run_round0_warmstart(
    cfg: &SoloTrainConfig,
    model: &mut SoloNet,
    optim: &mut ModuleOptimizer,
    replay: &mut VecDeque<SoloTrainingSample>,
    tr_state: &mut SoloTrainingState,
    state_path: &Path,
    best_bpk: &Path,
    best_llnn: &Path,
    device: &Device,
    rng: &mut StdRng,
    stop_flag: &AtomicBool,
) -> Result<bool> {
    let r0_shard = cfg.checkpoint_dir.join("replay-r00.lrb");
    let (ws_games, sp_sec) = if r0_shard.exists() {
        let loaded = load_solo_replay_shards(&cfg.checkpoint_dir, 0, cfg.replay_capacity)?;
        let n_smp = loaded.len();
        *replay = loaded;
        println!(
            "Loaded pre-computed warm-start shard {} ({n_smp} samples)",
            r0_shard.display()
        );
        (cfg.warmstart_games, 0.0)
    } else {
        let t0 = Instant::now();
        let ws = run_warmstart_ismcts128_batch(cfg.warmstart_games, 101)?;
        let elapsed = t0.elapsed().as_secs_f32();
        save_solo_replay_shard(&ws.samples, &r0_shard)?;
        for s in ws.samples {
            if replay.len() >= cfg.replay_capacity {
                replay.pop_front();
            }
            replay.push_back(s);
        }
        (ws.games, elapsed)
    };
    tr_state.total_games_played += ws_games;
    tr_state.total_samples_seen += replay.len();

    let val_start = (replay.len() * 9) / 10;
    let eff_ws_steps =
        ((val_start * 6) / cfg.batch_size.max(1)).clamp(120, cfg.warmstart_steps.max(120));
    let gt0 = Instant::now();
    let chunk = if eff_ws_steps <= 500 { 70 } else { 150 }.min(eff_ws_steps.max(1));
    let mut steps_done = 0usize;
    let mut pl = 0.0f32;
    let mut bce = 0.0f32;
    let mut zm = 0.0f32;
    let mut aux = 0.0f32;
    let mut best_val_score = f32::INFINITY;
    let mut best_r0_model = model.clone();
    let mut best_r0_step = 0usize;
    let mut interrupted = false;

    while steps_done < eff_ws_steps {
        if stop_flag.load(Ordering::SeqCst) {
            tracing::info!(
                steps_done,
                "Shutdown signal received during Round-00 warm-start; finalizing snapshot."
            );
            interrupted = true;
            break;
        }
        let this_steps = chunk.min(eff_ws_steps - steps_done);
        let prog0 = steps_done as f64 / eff_ws_steps.max(1) as f64;
        let prog1 = (steps_done + this_steps) as f64 / eff_ws_steps.max(1) as f64;
        let lr0 =
            6.0e-5 + (2.0e-4 - 6.0e-5) * 0.5 * (1.0 + (std::f64::consts::PI * prog0).cos());
        let lr1 =
            6.0e-5 + (2.0e-4 - 6.0e-5) * 0.5 * (1.0 + (std::f64::consts::PI * prog1).cos());
        let ws_val_w = (0.50 * (1.0 - 0.70 * prog0 as f32)).max(0.15);
        let (c_pl, c_bce, c_zm, c_aux) = run_gpu_train_epoch(
            model,
            optim,
            replay,
            val_start.max(1),
            None,
            cfg.batch_size.min(val_start.max(1)),
            this_steps,
            if steps_done == 0 {
                40.min(this_steps)
            } else {
                0
            },
            lr0,
            Some(lr1),
            ws_val_w,
            steps_done == 0,
            device,
            rng,
        )?;
        pl = c_pl;
        bce = c_bce;
        zm = c_zm;
        aux = c_aux;
        steps_done += this_steps;
        let snap = model.to_fast_net()?;
        snap.validate_finite().map_err(|e| {
            anyhow::anyhow!("non-finite weights during Round-00 warm-start at step {steps_done}: {e}")
        })?;
        let g = evaluate_heldout_gate(&snap, replay, val_start);
        let val_score = g.small_ce * 0.25 + g.large_ce * 0.65 + g.brier.max(0.185) * 1.8;
        let star = if val_score < best_val_score {
            best_val_score = val_score;
            best_r0_model = model.clone();
            best_r0_step = steps_done;
            " *"
        } else {
            ""
        };
        println!(
            "  [WS step {:>4}/{}] train(p:{:.3} bce:{:.3} z:{:.3}) | VAL Sm:{:.1}%/{:.3} Lg:{:.1}%/{:.1}%/{:.3} (KL:{:.3}) Br:{:.4} zM:{:.4}{}",
            steps_done,
            eff_ws_steps,
            c_pl,
            c_bce,
            c_zm,
            g.small_top1 * 100.0,
            g.small_ce,
            g.large_top1 * 100.0,
            g.large_top3 * 100.0,
            g.large_ce,
            g.large_kl,
            g.brier,
            g.z_mse,
            star,
        );
    }
    if best_r0_step > 0 && best_r0_step < steps_done {
        println!(
            "  >>> Restoring best held-out Round-00 snapshot from step {best_r0_step} (val_score={best_val_score:.3})"
        );
        *model = best_r0_model;
    }
    let gpu_sec = gt0.elapsed().as_secs_f32();
    let r0_fast = model.to_fast_net()?;
    r0_fast
        .validate_finite()
        .map_err(|e| anyhow::anyhow!("refusing to persist non-finite Round-00 checkpoint: {e}"))?;
    save_bpk_atomic(model, &cfg.checkpoint_dir.join("round-00.bpk"))?;
    write_llnn_atomic(&r0_fast, &cfg.checkpoint_dir.join("round-00.llnn"))?;

    let gate = evaluate_heldout_gate(&r0_fast, replay, val_start);
    let et0 = Instant::now();
    let (pol_w, az_w) =
        evaluate_four_archetypes(&r0_fast, cfg.eval_sims, cfg.eval_games_per_arch)?;
    let eval_sec = et0.elapsed().as_secs_f32();
    let mean_pol = pol_w.iter().sum::<f32>() / SOLO_V7_ARCHETYPE_COUNT as f32;
    let mean_az = az_w.iter().sum::<f32>() / SOLO_V7_ARCHETYPE_COUNT as f32;

    tr_state.best_round = 0;
    tr_state.best_mean_win_rate = mean_az;
    save_bpk_atomic(model, best_bpk)?;
    write_llnn_atomic(&r0_fast, best_llnn)?;
    atomic_write_json(state_path, tr_state, true)
        .with_context(|| format!("atomic write {}", state_path.display()))?;

    println!(
        "Round 00 (Widened Ismcts128 SL Warm-Start) | WS {:>4.1}s ({}g, {} train / {} val) | GPU {:>4.1}s (p:{:.3} bce:{:.3} z:{:.3} aux:{:.3}) | Eval {:>4.1}s | Pol {:>4.1}% | AZ({}) {:>4.1}%",
        sp_sec,
        ws_games,
        val_start,
        replay.len().saturating_sub(val_start),
        gpu_sec,
        pl,
        bce,
        zm,
        aux,
        eval_sec,
        mean_pol * 100.0,
        cfg.eval_sims,
        mean_az * 100.0,
    );
    println!(
        "  Held-out Gate: Small K<=8 (n={}) top1={:.1}% ce={:.3} | Large K>8 (n={}) top1={:.1}% top3={:.1}% ce={:.3} (KL={:.3}) | OOS Val (n={}) brier={:.4} z_mse={:.4} pwin={:.3} vs win={:.3}",
        gate.small_n,
        gate.small_top1 * 100.0,
        gate.small_ce,
        gate.large_n,
        gate.large_top1 * 100.0,
        gate.large_top3 * 100.0,
        gate.large_ce,
        gate.large_kl,
        gate.val_n,
        gate.brier,
        gate.z_mse,
        gate.mean_pwin,
        gate.mean_win,
    );
    print_arch_line("  Pol", &pol_w);
    print_arch_line("  AZ ", &az_w);
    print_arch_line("  Br0", &gate.brier_by_arch);

    if interrupted || cfg.round0_only {
        if cfg.round0_only {
            println!("=== Stopping after Round 00 (--round0-only) ===");
        }
        return Ok(true);
    }
    if gate.large_n >= 20
        && ((gate.large_top1 < 0.22 && gate.large_top3 < 0.48)
            || gate.large_kl > 0.95
            || gate.brier > 0.21)
    {
        anyhow::bail!(
            "Round-00 held-out gate FAILED (Large K top1 {:.1}%, top3 {:.1}%, ce {:.3}, KL {:.3}, OOS brier {:.4}); aborting before self-play!",
            gate.large_top1 * 100.0,
            gate.large_top3 * 100.0,
            gate.large_ce,
            gate.large_kl,
            gate.brier
        );
    }
    Ok(false)
}
