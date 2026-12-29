mod eval_gate;
mod gpu_step;
mod warmstart;

use crate::nn_model::{SoloNet, SoloNetConfig};
use crate::selfplay::{
    SOLO_V7_ARCHETYPE_COUNT, SoloSelfPlayConfig, SoloTrainingSample, load_solo_replay_shards,
    run_solo_selfplay_batch, save_solo_replay_shard,
};
use anyhow::{Context, Result};
use burn::grad_clipping::GradientClippingConfig;
use burn::module::Module;
use burn::optim::AdamWConfig;
use burn::prelude::*;
use eval_gate::{compute_oos_brier_by_arch, evaluate_four_archetypes, print_arch_line};
use gpu_step::run_gpu_train_epoch;
use lablife_lab::atomic_io::{atomic_write_bytes, atomic_write_json, atomic_write_with_tmp};
use lablife_lab::provenance::RunMetadata;
use lablife_solo_ai::SoloFastNet;
use rand::SeedableRng;
use rand::rngs::StdRng;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use warmstart::run_round0_warmstart;

#[derive(Debug, Clone)]
pub struct SoloTrainConfig {
    pub rounds: usize,
    pub resume: bool,
    pub round0_only: bool,
    pub games_per_round: usize,
    pub fast_sims: usize,
    pub full_sims: usize,
    pub full_prob: f64,
    pub batch_size: usize,
    pub train_steps_per_round: usize,
    pub replay_capacity: usize,
    pub learning_rate: f64,
    pub weight_decay: f32,
    pub eval_sims: usize,
    pub eval_games_per_arch: u32,
    pub warmstart_games: usize,
    pub warmstart_steps: usize,
    pub init_llnn: Option<PathBuf>,
    pub checkpoint_dir: PathBuf,
}

impl Default for SoloTrainConfig {
    fn default() -> Self {
        Self {
            rounds: 20,
            resume: false,
            round0_only: false,
            games_per_round: 320,
            fast_sims: 32,
            full_sims: 128,
            full_prob: 0.45,
            batch_size: 256,
            train_steps_per_round: 180,
            replay_capacity: 120_000,
            learning_rate: 1.5e-4,
            weight_decay: 1e-2,
            eval_sims: 96,
            eval_games_per_arch: 48,
            warmstart_games: 3200,
            warmstart_steps: 1600,
            init_llnn: None,
            checkpoint_dir: PathBuf::from("checkpoints/solo-v7"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct SoloTrainingState {
    pub completed_round: usize,
    pub best_round: usize,
    pub best_mean_win_rate: f32,
    pub total_games_played: usize,
    pub total_samples_seen: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<RunMetadata>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SoloRoundMetrics {
    round: usize,
    new_samples: usize,
    full_policy_samples: usize,
    replay_size: usize,
    avg_turns: f32,
    p_loss: f32,
    bce_loss: f32,
    z_mse: f32,
    aux_loss: f32,
    oos_brier_by_arch: [f32; SOLO_V7_ARCHETYPE_COUNT],
    eval_pol_win_by_arch: [f32; SOLO_V7_ARCHETYPE_COUNT],
    eval_az_win_by_arch: [f32; SOLO_V7_ARCHETYPE_COUNT],
    mean_az_win: f32,
    lr: f64,
    sp_sec: f32,
    gpu_sec: f32,
    eval_sec: f32,
    is_new_best: bool,
}

/// Atomically persists a Burn `.bpk` checkpoint via a unique sibling temp `.bpk` path
/// (`save_file` -> `sync_all` -> `rename`), cleaning up the temp file on any error.
pub(super) fn save_bpk_atomic(model: &SoloNet, path: &Path) -> Result<()> {
    atomic_write_with_tmp(path, ".bpk", |tmp| {
        model
            .clone()
            .save_file(tmp)
            .map_err(|e| anyhow::anyhow!("save bpk {}: {e}", tmp.display()))
    })
}

/// Returns the LR warmup step count for `round`: warms up on Round 1 AND on the first round
/// after `--resume` (`round == start_round`) because `AdamW` moments start fresh!
pub(super) fn round_warmup_steps(
    round: usize,
    start_round: usize,
    resumed: bool,
    steps_run: usize,
) -> usize {
    if round == 1 || (resumed && round == start_round) {
        40.min(steps_run)
    } else {
        0
    }
}

pub(super) fn write_llnn_atomic(net: &SoloFastNet, path: &Path) -> Result<()> {
    net.validate_finite().map_err(|e| {
        anyhow::anyhow!(
            "refusing to persist non-finite LLNN {}: {e}",
            path.display()
        )
    })?;
    atomic_write_bytes(path, &net.to_bytes())
        .with_context(|| format!("atomic write LLNN {}", path.display()))?;
    Ok(())
}

pub fn run_solo_training(cfg: &SoloTrainConfig, stop_flag: &AtomicBool) -> Result<()> {
    std::fs::create_dir_all(&cfg.checkpoint_dir)?;
    let state_path = cfg.checkpoint_dir.join("state.json");
    let metrics_path = cfg.checkpoint_dir.join("metrics.jsonl");
    let best_bpk = cfg.checkpoint_dir.join("best.bpk");
    let best_llnn = cfg.checkpoint_dir.join("best.llnn");
    let swa_llnn = cfg.checkpoint_dir.join("swa.llnn");

    let run_meta = RunMetadata::capture(
        "lablife-solo-az train",
        &format!(
            "rounds={};games_per_round={};fast_sims={};full_sims={};lr={};dir={}",
            cfg.rounds,
            cfg.games_per_round,
            cfg.fast_sims,
            cfg.full_sims,
            cfg.learning_rate,
            cfg.checkpoint_dir.display()
        ),
        None,
        Some("42".to_owned()),
    );
    tracing::info!(
        run_id = %run_meta.run_id,
        git_sha = %run_meta.git_sha,
        host = %run_meta.host,
        checkpoint_dir = %cfg.checkpoint_dir.display(),
        "Starting Solo AlphaZero training run"
    );

    let device = Device::default().autodiff();
    let net_cfg = SoloNetConfig::new();
    let mut model = SoloNet::new(&net_cfg, &device);
    let mut optim = AdamWConfig::new()
        .with_weight_decay(cfg.weight_decay)
        .with_grad_clipping(Some(GradientClippingConfig::Norm(1.0)))
        .init();

    let mut replay: VecDeque<SoloTrainingSample> = VecDeque::with_capacity(cfg.replay_capacity);
    let mut tr_state = SoloTrainingState {
        completed_round: 0,
        best_round: 0,
        best_mean_win_rate: -1.0,
        total_games_played: 0,
        total_samples_seen: 0,
        last_run: Some(run_meta.clone()),
    };

    let mut rng = StdRng::seed_from_u64(42);

    let (start_round, resumed) = if cfg.resume && state_path.exists() {
        let raw = std::fs::read_to_string(&state_path)?;
        tr_state = serde_json::from_str(&raw)?;
        tr_state.last_run = Some(run_meta.clone());
        let latest = cfg
            .checkpoint_dir
            .join(format!("round-{:02}.bpk", tr_state.completed_round));
        model = model
            .try_load_file(&latest)
            .map_err(|e| anyhow::anyhow!("load bpk {}: {e}", latest.display()))?;
        replay = load_solo_replay_shards(
            &cfg.checkpoint_dir,
            tr_state.completed_round,
            cfg.replay_capacity,
        )?;
        println!(
            "=== Resumed Solo AlphaZero at Round {} (best: round-{:02} @ {:.1}% mean AZ win, replay: {}) ===",
            tr_state.completed_round + 1,
            tr_state.best_round,
            tr_state.best_mean_win_rate * 100.0,
            replay.len()
        );
        (tr_state.completed_round + 1, true)
    } else {
        if state_path.exists() {
            anyhow::bail!(
                "Refusing to overwrite existing run in {} without --resume",
                cfg.checkpoint_dir.display()
            );
        }
        if let Some(ref init_path) = cfg.init_llnn {
            let bytes = std::fs::read(init_path)
                .with_context(|| format!("read init LLNN {}", init_path.display()))?;
            let src = SoloFastNet::from_bytes(&bytes)
                .map_err(|e| anyhow::anyhow!("decode init LLNN {}: {e}", init_path.display()))?;
            model = model.load_from_fast_net(&src, &device)?;
            println!(
                "Initialized SoloNet weights from LLNN {}",
                init_path.display()
            );
        }
        if cfg.warmstart_games > 0 {
            let stop_early = run_round0_warmstart(
                cfg,
                &mut model,
                &mut optim,
                &mut replay,
                &mut tr_state,
                &state_path,
                &best_bpk,
                &best_llnn,
                &device,
                &mut rng,
                stop_flag,
            )?;
            if stop_early || cfg.round0_only {
                return Ok(());
            }
        }
        (1, false)
    };

    let total_t0 = Instant::now();
    for round in start_round..=cfg.rounds {
        if stop_flag.load(Ordering::SeqCst) {
            tracing::info!(
                completed_round = tr_state.completed_round,
                "Shutdown signal received before round {round}; stopping cleanly."
            );
            break;
        }
        let sp_cfg = SoloSelfPlayConfig {
            games_per_round: cfg.games_per_round,
            fast_sims: cfg.fast_sims,
            full_sims: cfg.full_sims,
            full_prob: cfg.full_prob,
            ..SoloSelfPlayConfig::default()
        };

        let sp_t0 = Instant::now();
        let fast_net = model.to_fast_net()?;
        let sp = run_solo_selfplay_batch(&fast_net, round, &sp_cfg)?;
        let sp_sec = sp_t0.elapsed().as_secs_f32();
        let new_samples = sp.samples.len();
        let oos_brier = compute_oos_brier_by_arch(&fast_net, &sp.samples);

        save_solo_replay_shard(
            &sp.samples,
            &cfg.checkpoint_dir.join(format!("replay-r{round:02}.lrb")),
        )?;
        for s in sp.samples {
            if replay.len() >= cfg.replay_capacity {
                replay.pop_front();
            }
            replay.push_back(s);
        }
        tr_state.total_games_played += sp.games;
        tr_state.total_samples_seen += new_samples;

        let denom = cfg.rounds.saturating_sub(1).max(1) as f64;
        let progress = ((round.saturating_sub(1)) as f64 / denom).clamp(0.0, 1.0);
        let lr = cfg.learning_rate
            * (0.133 + 0.867 * 0.5 * (1.0 + (std::f64::consts::PI * progress).cos()));
        let steps_run = ((new_samples * 6) / cfg.batch_size.max(1)).clamp(
            120.min(cfg.train_steps_per_round.max(1)),
            cfg.train_steps_per_round.max(1),
        );
        let warmup_steps = round_warmup_steps(round, start_round, resumed, steps_run);

        let tr_t0 = Instant::now();
        let recent_start = replay.len().saturating_sub(new_samples);
        let (pl, bce, zm, aux) = run_gpu_train_epoch(
            &mut model,
            &mut optim,
            &replay,
            replay.len(),
            Some(recent_start),
            cfg.batch_size.min(replay.len()),
            steps_run,
            warmup_steps,
            lr,
            None,
            0.50,
            false,
            &device,
            &mut rng,
        )?;
        let gpu_sec = tr_t0.elapsed().as_secs_f32();

        let new_fast = model.to_fast_net()?;
        new_fast.validate_finite().map_err(|e| {
            anyhow::anyhow!("refusing to persist non-finite checkpoint after round {round:02}: {e}")
        })?;
        save_bpk_atomic(
            &model,
            &cfg.checkpoint_dir.join(format!("round-{round:02}.bpk")),
        )?;
        write_llnn_atomic(
            &new_fast,
            &cfg.checkpoint_dir.join(format!("round-{round:02}.llnn")),
        )?;

        let eval_t0 = Instant::now();
        let (pol_w, az_w) =
            evaluate_four_archetypes(&new_fast, cfg.eval_sims, cfg.eval_games_per_arch)?;
        let eval_sec = eval_t0.elapsed().as_secs_f32();
        let mean_az = az_w.iter().sum::<f32>() / SOLO_V7_ARCHETYPE_COUNT as f32;
        let is_new_best = mean_az > tr_state.best_mean_win_rate;
        if is_new_best {
            tr_state.best_round = round;
            tr_state.best_mean_win_rate = mean_az;
            save_bpk_atomic(&model, &best_bpk)?;
            write_llnn_atomic(&new_fast, &best_llnn)?;
        }
        tr_state.completed_round = round;
        tr_state.last_run = Some(run_meta.clone());
        atomic_write_json(&state_path, &tr_state, true)
            .with_context(|| format!("atomic write {}", state_path.display()))?;

        let rec = SoloRoundMetrics {
            round,
            new_samples,
            full_policy_samples: sp.full_policy_samples,
            replay_size: replay.len(),
            avg_turns: sp.avg_turns,
            p_loss: pl,
            bce_loss: bce,
            z_mse: zm,
            aux_loss: aux,
            oos_brier_by_arch: oos_brier,
            eval_pol_win_by_arch: pol_w,
            eval_az_win_by_arch: az_w,
            mean_az_win: mean_az,
            lr,
            sp_sec,
            gpu_sec,
            eval_sec,
            is_new_best,
        };
        let mut mf = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&metrics_path)?;
        writeln!(mf, "{}", serde_json::to_string(&rec)?)?;
        mf.sync_data()?;

        let tag = if is_new_best { " [BEST]" } else { "" };
        println!(
            "Round {:>2}/{} | SP {:>5.1}s ({}g, {} smp, {:.1}t, spW:{:>4.1}%) | GPU {:>4.1}s (p:{:.3} bce:{:.3} z:{:.3} aux:{:.3} lr:{:.1e}) | Eval {:>4.1}s | Pol {:>4.1}% | AZ {:>4.1}% | tot {:>5.0}s{}",
            round,
            cfg.rounds,
            sp_sec,
            sp.completed,
            new_samples,
            sp.avg_turns,
            (sp.win_rates_by_arch.iter().sum::<f32>() / SOLO_V7_ARCHETYPE_COUNT as f32) * 100.0,
            gpu_sec,
            pl,
            bce,
            zm,
            aux,
            lr,
            eval_sec,
            (pol_w.iter().sum::<f32>() / SOLO_V7_ARCHETYPE_COUNT as f32) * 100.0,
            mean_az * 100.0,
            total_t0.elapsed().as_secs_f32(),
            tag
        );
        print_arch_line("  SP ", &sp.win_rates_by_arch);
        print_arch_line("  Pol", &pol_w);
        print_arch_line("  AZ ", &az_w);
        print_arch_line("  Br ", &oos_brier);
    }

    export_second_half_swa(cfg, &net_cfg, tr_state.completed_round, &swa_llnn)?;
    Ok(())
}

fn export_second_half_swa(
    cfg: &SoloTrainConfig,
    net_cfg: &SoloNetConfig,
    last_round: usize,
    swa_llnn: &Path,
) -> Result<()> {
    if last_round == 0 {
        return Ok(());
    }
    let swa_start = (last_round / 2).max(1);
    let swa_rounds: Vec<usize> = (swa_start..=last_round).rev().take(6).collect();
    let mut swa_nets = Vec::new();
    for r in &swa_rounds {
        let bpk = cfg.checkpoint_dir.join(format!("round-{r:02}.bpk"));
        if bpk.exists() {
            let m = SoloNet::new(net_cfg, &Device::default())
                .try_load_file(&bpk)
                .map_err(|e| anyhow::anyhow!("load bpk {}: {e}", bpk.display()))?;
            swa_nets.push(m.to_fast_net()?);
        }
    }
    if !swa_nets.is_empty() {
        let refs: Vec<&SoloFastNet> = swa_nets.iter().collect();
        let swa = SoloFastNet::average(&refs).map_err(|e| anyhow::anyhow!(e))?;
        write_llnn_atomic(&swa, swa_llnn)?;
        println!(
            "=== Exported SWA ({} checkpoints: rounds {:?}) -> {} ===",
            swa_nets.len(),
            swa_rounds,
            swa_llnn.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{round_warmup_steps, write_llnn_atomic};
    use lablife_solo_ai::SoloFastNet;

    #[test]
    fn resume_triggers_warmup_on_first_resumed_round_even_past_round_1() {
        assert_eq!(round_warmup_steps(1, 1, false, 180), 40);
        assert_eq!(round_warmup_steps(2, 1, false, 180), 0);
        assert_eq!(round_warmup_steps(5, 5, true, 180), 40);
        assert_eq!(round_warmup_steps(5, 5, true, 20), 20);
        assert_eq!(round_warmup_steps(6, 5, true, 180), 0);
    }

    #[test]
    fn write_llnn_atomic_refuses_non_finite_or_f16_overflow_weights() {
        struct TestTempDir(std::path::PathBuf);
        impl TestTempDir {
            fn new(prefix: &str) -> Self {
                static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let base = std::env::temp_dir();
                let pid = std::process::id();
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                loop {
                    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let name = format!("{prefix}-{pid}-{nanos}-{seq}");
                    let path = base.join(name);
                    match std::fs::create_dir(&path) {
                        Ok(()) => return Self(path),
                        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(err) => panic!("mkdir {}: {err}", path.display()),
                    }
                }
            }
        }
        impl Drop for TestTempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir = TestTempDir::new("lablife-solo-finite-guard");

        let mut net_nan = SoloFastNet::deterministic_random(7);
        net_nan.val_fc2.w_t[0] = f32::NAN;
        let p_nan = dir.0.join("nan.llnn");
        assert!(write_llnn_atomic(&net_nan, &p_nan).is_err());
        assert!(!p_nan.exists(), "non-finite LLNN must never be persisted");

        let mut net_inf = SoloFastNet::deterministic_random(7);
        net_inf.in_ln.gamma[0] = f32::INFINITY;
        let p_inf = dir.0.join("inf.llnn");
        assert!(write_llnn_atomic(&net_inf, &p_inf).is_err());
        assert!(!p_inf.exists());

        let mut net_f16_ovf = SoloFastNet::deterministic_random(7);
        net_f16_ovf.act_skip.w_t[0] = 100_000.0;
        let p_ovf = dir.0.join("ovf.llnn");
        assert!(write_llnn_atomic(&net_f16_ovf, &p_ovf).is_err());
        assert!(!p_ovf.exists());

        let net_ok = SoloFastNet::deterministic_random(7);
        let p_ok = dir.0.join("ok.llnn");
        write_llnn_atomic(&net_ok, &p_ok).expect("valid finite net writes cleanly");
        assert!(p_ok.exists());
    }
}
