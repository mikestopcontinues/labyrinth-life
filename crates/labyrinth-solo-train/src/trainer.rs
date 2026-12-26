use crate::nn_model::{SoloNet, SoloNetConfig};
use crate::selfplay::{
    load_solo_replay_shards, run_solo_selfplay_batch, run_warmstart_ismcts128_batch,
    save_solo_replay_shard, solo_v6_eval_configs, SoloSelfPlayConfig, SoloTrainingSample,
    SOLO_V6_ARCHETYPE_COUNT, SOLO_V6_ARCHETYPE_NAMES,
};
use anyhow::Result;
use burn::grad_clipping::GradientClippingConfig;
use burn::module::Module;
use burn::optim::{AdamWConfig, GradientsParams, ModuleOptimizer};
use burn::prelude::*;
use labyrinth_deck::DeckGenerationConfig;
use labyrinth_rules::types::default_canonical_deck;
use labyrinth_solo_ai::{
    play_solo_game_with_net, SoloFastNet, SoloFastWorkspace, SoloGumbelConfig, ACTION_DIM,
    INPUT_DIM, MAX_CANDIDATE_ACTIONS, RULE_DIM,
};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// 4 K-buckets (`<= 8`, `<= 24`, `<= 40`, `<= 64`) cut wasted `O(K^2)` attention padding on GPU!
const SMALL_K_BUCKET_MAX: usize = 8;
const K_BUCKET_CAPS: [usize; 4] = [8, 24, 40, MAX_CANDIDATE_ACTIONS];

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
    pub init_slz: Option<PathBuf>,
    pub checkpoint_dir: PathBuf,
}

impl Default for SoloTrainConfig {
    fn default() -> Self {
        Self {
            rounds: 8,
            resume: false,
            round0_only: false,
            games_per_round: 240,
            fast_sims: 32,
            full_sims: 128,
            full_prob: 0.35,
            batch_size: 256,
            train_steps_per_round: 100,
            replay_capacity: 140_000,
            learning_rate: 1.2e-4,
            weight_decay: 3e-3,
            eval_sims: 48,
            eval_games_per_arch: 32,
            warmstart_games: 3200,
            warmstart_steps: 600,
            init_slz: None,
            checkpoint_dir: PathBuf::from("checkpoints/solo-v6"),
        }
    }
}

struct HeldoutGateStats {
    small_n: u32,
    small_top1: f32,
    small_ce: f32,
    large_n: u32,
    large_top1: f32,
    large_top3: f32,
    large_ce: f32,
    large_kl: f32,
    val_n: u32,
    brier: f32,
    z_mse: f32,
    mean_pwin: f32,
    mean_win: f32,
    brier_by_arch: [f32; SOLO_V6_ARCHETYPE_COUNT],
}

fn evaluate_heldout_gate(
    net: &SoloFastNet,
    replay: &VecDeque<SoloTrainingSample>,
    val_start: usize,
) -> HeldoutGateStats {
    let val_samples: Vec<&SoloTrainingSample> = replay.iter().skip(val_start).collect();
    let per_item: Vec<_> = val_samples
        .par_iter()
        .map_init(SoloFastWorkspace::new, |ws, s| {
            let k = s.action_feats.len();
            if k == 0 {
                return None;
            }
            let mut rf = [0.0f32; RULE_DIM];
            rf.copy_from_slice(&s.input_feat[0..RULE_DIM]);
            let rc = net.prepare_rule_cache(&rf);
            let ev = net.evaluate_with_rule_cache_ws(&s.input_feat, &s.action_feats, &rc, ws);
            let target_arg = s
                .policy_target
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map_or(0, |(i, _)| i);
            let mut order: Vec<usize> = (0..k).collect();
            order.sort_by(|&a, &b| ev.priors[b].total_cmp(&ev.priors[a]));
            let top1 = order[0] == target_arg;
            let top3 = order.iter().take(3).any(|&i| i == target_arg);
            let ce: f32 = s
                .policy_target
                .iter()
                .zip(&ev.priors)
                .map(|(&t, &p)| -t * p.max(1e-8).ln())
                .sum();
            let ent: f32 = s
                .policy_target
                .iter()
                .filter(|&&t| t > 1e-8)
                .map(|&t| -t * t.ln())
                .sum();
            let err = ev.val_pwin - s.win_target;
            let z_err = ev.val_z - s.z_target;
            Some((
                k <= SMALL_K_BUCKET_MAX,
                s.policy_weight > 0.5,
                top1,
                top3,
                ce,
                (ce - ent).max(0.0),
                err * err,
                z_err * z_err,
                ev.val_pwin,
                s.win_target,
                (s.archetype_idx as usize).min(SOLO_V6_ARCHETYPE_COUNT - 1),
            ))
        })
        .flatten()
        .collect();

    let mut small_n = 0u32;
    let mut small_t1 = 0u32;
    let mut small_ce = 0.0f64;
    let mut large_n = 0u32;
    let mut large_t1 = 0u32;
    let mut large_t3 = 0u32;
    let mut large_ce = 0.0f64;
    let mut large_kl = 0.0f64;
    let mut val_n = 0u32;
    let mut brier = 0.0f64;
    let mut z_mse = 0.0f64;
    let mut pwin_sum = 0.0f64;
    let mut win_sum = 0.0f64;
    let mut arch_brier = [0.0f64; SOLO_V6_ARCHETYPE_COUNT];
    let mut arch_cnt = [0u32; SOLO_V6_ARCHETYPE_COUNT];

    for (is_small, has_pol, top1, top3, ce, kl, br, zm, pw, wt, ai) in per_item {
        if has_pol {
            if is_small {
                small_n += 1;
                if top1 {
                    small_t1 += 1;
                }
                small_ce += f64::from(ce);
            } else {
                large_n += 1;
                if top1 {
                    large_t1 += 1;
                }
                if top3 {
                    large_t3 += 1;
                }
                large_ce += f64::from(ce);
                large_kl += f64::from(kl);
            }
        }
        val_n += 1;
        brier += f64::from(br);
        z_mse += f64::from(zm);
        pwin_sum += f64::from(pw);
        win_sum += f64::from(wt);
        arch_brier[ai] += f64::from(br);
        arch_cnt[ai] += 1;
    }

    let mut brier_by_arch = [0.0f32; SOLO_V6_ARCHETYPE_COUNT];
    for i in 0..SOLO_V6_ARCHETYPE_COUNT {
        if arch_cnt[i] > 0 {
            brier_by_arch[i] = (arch_brier[i] / f64::from(arch_cnt[i])) as f32;
        }
    }
    HeldoutGateStats {
        small_n,
        small_top1: small_t1 as f32 / small_n.max(1) as f32,
        small_ce: (small_ce / f64::from(small_n.max(1))) as f32,
        large_n,
        large_top1: large_t1 as f32 / large_n.max(1) as f32,
        large_top3: large_t3 as f32 / large_n.max(1) as f32,
        large_ce: (large_ce / f64::from(large_n.max(1))) as f32,
        large_kl: (large_kl / f64::from(large_n.max(1))) as f32,
        val_n,
        brier: (brier / f64::from(val_n.max(1))) as f32,
        z_mse: (z_mse / f64::from(val_n.max(1))) as f32,
        mean_pwin: (pwin_sum / f64::from(val_n.max(1))) as f32,
        mean_win: (win_sum / f64::from(val_n.max(1))) as f32,
        brier_by_arch,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SoloTrainingState {
    completed_round: usize,
    best_round: usize,
    best_mean_win_rate: f32,
    total_games_played: usize,
    total_samples_seen: usize,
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
    oos_brier_by_arch: [f32; SOLO_V6_ARCHETYPE_COUNT],
    eval_pol_win_by_arch: [f32; SOLO_V6_ARCHETYPE_COUNT],
    eval_az_win_by_arch: [f32; SOLO_V6_ARCHETYPE_COUNT],
    mean_az_win: f32,
    lr: f64,
    sp_sec: f32,
    gpu_sec: f32,
    eval_sec: f32,
    is_new_best: bool,
}

fn save_bpk(model: &SoloNet, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    model
        .clone()
        .save_file(path)
        .map_err(|e| anyhow::anyhow!("save bpk {}: {e}", path.display()))?;
    Ok(())
}

fn write_slz_atomic(net: &SoloFastNet, path: &Path) -> Result<()> {
    let tmp = path.with_extension("slz.tmp");
    std::fs::write(&tmp, net.to_bytes())?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn evaluate_four_archetypes(
    net: &SoloFastNet,
    eval_sims: usize,
    games_per_arch: u32,
) -> Result<([f32; SOLO_V6_ARCHETYPE_COUNT], [f32; SOLO_V6_ARCHETYPE_COUNT])> {
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    let eval_cfgs = solo_v6_eval_configs();
    let jobs: Vec<(usize, usize, bool, u32)> = eval_cfgs
        .iter()
        .enumerate()
        .flat_map(|(pos, &(arch_idx, _))| {
            let ai = arch_idx as usize;
            (0..games_per_arch).flat_map(move |i| [(pos, ai, false, i), (pos, ai, true, i)])
        })
        .collect();
    let outcomes: Vec<(usize, bool, u32)> = jobs
        .into_par_iter()
        .map(|(pos, ai, is_az, i)| {
            let cfg = &eval_cfgs[pos].1;
            let (seed, search_cfg, act_seed) = if is_az {
                (
                    format!("solo-eval-az:{ai}:{i}"),
                    SoloGumbelConfig::eval_az(eval_sims),
                    0x4001_u64.wrapping_add(u64::from(i) * 97 + ai as u64 * 17),
                )
            } else {
                (
                    format!("solo-eval-pol:{ai}:{i}"),
                    SoloGumbelConfig::policy_only(),
                    0x2001_u64.wrapping_add(u64::from(i) * 97 + ai as u64 * 17),
                )
            };
            let res = play_solo_game_with_net(&seed, cfg.clone(), cards.clone(), net, search_cfg, act_seed);
            (ai, is_az, u32::from(res.is_ok_and(|r| r.won)))
        })
        .collect();

    let mut pol_wins = [0u32; SOLO_V6_ARCHETYPE_COUNT];
    let mut az_wins = [0u32; SOLO_V6_ARCHETYPE_COUNT];
    for (ai, is_az, w) in outcomes {
        if is_az {
            az_wins[ai] += w;
        } else {
            pol_wins[ai] += w;
        }
    }
    let denom = games_per_arch.max(1) as f32;
    let mut pol_w = [0.0f32; SOLO_V6_ARCHETYPE_COUNT];
    let mut az_w = [0.0f32; SOLO_V6_ARCHETYPE_COUNT];
    for i in 0..SOLO_V6_ARCHETYPE_COUNT {
        pol_w[i] = pol_wins[i] as f32 / denom;
        az_w[i] = az_wins[i] as f32 / denom;
    }
    Ok((pol_w, az_w))
}

fn compute_oos_brier_by_arch(
    net: &SoloFastNet,
    samples: &[SoloTrainingSample],
) -> [f32; SOLO_V6_ARCHETYPE_COUNT] {
    let stride = (samples.len() / 384).max(1);
    let probes: Vec<&SoloTrainingSample> = samples.iter().step_by(stride).take(384).collect();
    let pairs: Vec<(usize, f32)> = probes
        .par_iter()
        .map_init(SoloFastWorkspace::new, |ws, s| {
            let mut rf = [0.0f32; RULE_DIM];
            rf.copy_from_slice(&s.input_feat[0..RULE_DIM]);
            let rc = net.prepare_rule_cache(&rf);
            let ev = net.evaluate_with_rule_cache_ws(&s.input_feat, &s.action_feats, &rc, ws);
            let err = ev.val_pwin - s.win_target;
            ((s.archetype_idx as usize).min(SOLO_V6_ARCHETYPE_COUNT - 1), err * err)
        })
        .collect();
    let mut sums = [0.0f32; SOLO_V6_ARCHETYPE_COUNT];
    let mut cnts = [0u32; SOLO_V6_ARCHETYPE_COUNT];
    for (ai, br) in pairs {
        sums[ai] += br;
        cnts[ai] += 1;
    }
    let mut out = [0.0f32; SOLO_V6_ARCHETYPE_COUNT];
    for i in 0..SOLO_V6_ARCHETYPE_COUNT {
        if cnts[i] > 0 {
            out[i] = sums[i] / cnts[i] as f32;
        }
    }
    out
}

pub fn run_solo_training(cfg: &SoloTrainConfig) -> Result<()> {
    std::fs::create_dir_all(&cfg.checkpoint_dir)?;
    let state_path = cfg.checkpoint_dir.join("state.json");
    let metrics_path = cfg.checkpoint_dir.join("metrics.jsonl");
    let best_bpk = cfg.checkpoint_dir.join("best.bpk");
    let best_slz = cfg.checkpoint_dir.join("best.slz");
    let swa_slz = cfg.checkpoint_dir.join("swa.slz");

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
    };

    let mut rng = StdRng::seed_from_u64(42);

    let start_round = if cfg.resume && state_path.exists() {
        let raw = std::fs::read_to_string(&state_path)?;
        tr_state = serde_json::from_str(&raw)?;
        let latest = cfg
            .checkpoint_dir
            .join(format!("round-{:02}.bpk", tr_state.completed_round));
        model = model.load_file(&latest);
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
        tr_state.completed_round + 1
    } else {
        if state_path.exists() {
            anyhow::bail!(
                "Refusing to overwrite existing run in {} without --resume",
                cfg.checkpoint_dir.display()
            );
        }
        if let Some(ref init_path) = cfg.init_slz {
            let bytes = std::fs::read(init_path)?;
            let src = SoloFastNet::from_bytes(&bytes).map_err(|e| anyhow::anyhow!(e))?;
            model = model.load_from_fast_net(&src, &device);
            println!("Initialized SoloNet weights from SLZ1 {}", init_path.display());
        }
        // Round 00: Stratified Ismcts128 warm-start on true terminal outcomes!
        // Reuses a pre-generated `replay-r00.slrb` (e.g. offloaded to Cosmo!) if already present.
        if cfg.warmstart_games > 0 {
            let r0_shard = cfg.checkpoint_dir.join("replay-r00.slrb");
            let (ws_games, sp_sec) = if r0_shard.exists() {
                let loaded = load_solo_replay_shards(&cfg.checkpoint_dir, 0, cfg.replay_capacity)?;
                let n_smp = loaded.len();
                replay = loaded;
                println!("Loaded pre-computed warm-start shard {} ({n_smp} samples)", r0_shard.display());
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

            // Hold out the final 10% of `replay-r00.slrb` (unseen expert + off-policy games!)
            // during Round-00 training to track true OOS top-1 / CE / Brier and early-stop at peak!
            let val_start = (replay.len() * 9) / 10;
            let gt0 = Instant::now();
            let chunk = 100usize.min(cfg.warmstart_steps.max(1));
            let mut steps_done = 0usize;
            let mut pl = 0.0f32;
            let mut bce = 0.0f32;
            let mut zm = 0.0f32;
            let mut aux = 0.0f32;
            let mut best_val_score = f32::INFINITY;
            let mut best_r0_model = model.clone();
            let mut best_r0_step = 0usize;
            while steps_done < cfg.warmstart_steps {
                let this_steps = chunk.min(cfg.warmstart_steps - steps_done);
                let prog0 = steps_done as f64 / cfg.warmstart_steps.max(1) as f64;
                let prog1 = (steps_done + this_steps) as f64 / cfg.warmstart_steps.max(1) as f64;
                let lr0 = 1.2e-4 + (3.0e-4 - 1.2e-4) * 0.5 * (1.0 + (std::f64::consts::PI * prog0).cos());
                let lr1 = 1.2e-4 + (3.0e-4 - 1.2e-4) * 0.5 * (1.0 + (std::f64::consts::PI * prog1).cos());
                let (c_pl, c_bce, c_zm, c_aux) = run_gpu_train_epoch(
                    &mut model,
                    &mut optim,
                    &replay,
                    val_start.max(1),
                    None,
                    cfg.batch_size.min(val_start.max(1)),
                    this_steps,
                    if steps_done == 0 { 40.min(this_steps) } else { 0 },
                    lr0,
                    Some(lr1),
                    0.30,
                    steps_done == 0,
                    &device,
                    &mut rng,
                );
                pl = c_pl;
                bce = c_bce;
                zm = c_zm;
                aux = c_aux;
                steps_done += this_steps;
                let snap = model.to_fast_net();
                let g = evaluate_heldout_gate(&snap, &replay, val_start);
                let val_score = g.small_ce * 0.45 + g.large_ce * 0.55 + g.brier * 2.0;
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
                    cfg.warmstart_steps,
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
                println!("  >>> Restoring best held-out Round-00 snapshot from step {best_r0_step} (val_score={best_val_score:.3})");
                model = best_r0_model;
            }
            let gpu_sec = gt0.elapsed().as_secs_f32();
            save_bpk(&model, &cfg.checkpoint_dir.join("round-00.bpk"))?;
            let r0_fast = model.to_fast_net();
            write_slz_atomic(&r0_fast, &cfg.checkpoint_dir.join("round-00.slz"))?;

            let gate = evaluate_heldout_gate(&r0_fast, &replay, val_start);
            let et0 = Instant::now();
            let (pol_w, az_w) =
                evaluate_four_archetypes(&r0_fast, cfg.eval_sims, cfg.eval_games_per_arch)?;
            let eval_sec = et0.elapsed().as_secs_f32();
            let mean_pol = pol_w.iter().sum::<f32>() / SOLO_V6_ARCHETYPE_COUNT as f32;
            let mean_az = az_w.iter().sum::<f32>() / SOLO_V6_ARCHETYPE_COUNT as f32;

            tr_state.best_round = 0;
            tr_state.best_mean_win_rate = mean_az;
            save_bpk(&model, &best_bpk)?;
            write_slz_atomic(&r0_fast, &best_slz)?;
            std::fs::write(&state_path, serde_json::to_string_pretty(&tr_state)?)?;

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

            if cfg.round0_only {
                println!("=== Stopping after Round 00 (--round0-only) ===");
                return Ok(());
            }
            if gate.large_n >= 20
                && ((gate.large_top1 < 0.08 && gate.large_top3 < 0.22)
                    || gate.large_kl > 1.60
                    || gate.brier > 0.26)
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
        }
        1
    };

    let total_t0 = Instant::now();
    for round in start_round..=cfg.rounds {
        let sp_cfg = SoloSelfPlayConfig {
            games_per_round: cfg.games_per_round,
            fast_sims: cfg.fast_sims,
            full_sims: cfg.full_sims,
            full_prob: cfg.full_prob,
            ..SoloSelfPlayConfig::default()
        };

        let sp_t0 = Instant::now();
        let fast_net = model.to_fast_net();
        let sp = run_solo_selfplay_batch(&fast_net, round, &sp_cfg)?;
        let sp_sec = sp_t0.elapsed().as_secs_f32();
        let new_samples = sp.samples.len();
        let oos_brier = compute_oos_brier_by_arch(&fast_net, &sp.samples);

        save_solo_replay_shard(
            &sp.samples,
            &cfg.checkpoint_dir.join(format!("replay-r{round:02}.slrb")),
        )?;
        for s in sp.samples {
            if replay.len() >= cfg.replay_capacity {
                replay.pop_front();
            }
            replay.push_back(s);
        }
        tr_state.total_games_played += sp.games;
        tr_state.total_samples_seen += new_samples;

        // Cosine LR schedule across all self-play rounds + gentle Round-1 warmup handoff!
        let denom = cfg.rounds.saturating_sub(1).max(1) as f64;
        let progress = ((round.saturating_sub(1)) as f64 / denom).clamp(0.0, 1.0);
        let lr = cfg.learning_rate
            * (0.15 + 0.85 * 0.5 * (1.0 + (std::f64::consts::PI * progress).cos()));
        let steps_run = ((new_samples * 2) / cfg.batch_size.max(1))
            .clamp(60, cfg.train_steps_per_round);
        let warmup_steps = if round == 1 { 30 } else { 0 };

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
            0.60,
            false,
            &device,
            &mut rng,
        );
        let gpu_sec = tr_t0.elapsed().as_secs_f32();

        save_bpk(&model, &cfg.checkpoint_dir.join(format!("round-{round:02}.bpk")))?;
        let new_fast = model.to_fast_net();
        write_slz_atomic(
            &new_fast,
            &cfg.checkpoint_dir.join(format!("round-{round:02}.slz")),
        )?;

        let eval_t0 = Instant::now();
        let (pol_w, az_w) =
            evaluate_four_archetypes(&new_fast, cfg.eval_sims, cfg.eval_games_per_arch)?;
        let eval_sec = eval_t0.elapsed().as_secs_f32();
        let mean_az = az_w.iter().sum::<f32>() / SOLO_V6_ARCHETYPE_COUNT as f32;
        let is_new_best = mean_az > tr_state.best_mean_win_rate;
        if is_new_best {
            tr_state.best_round = round;
            tr_state.best_mean_win_rate = mean_az;
            save_bpk(&model, &best_bpk)?;
            write_slz_atomic(&new_fast, &best_slz)?;
        }
        tr_state.completed_round = round;
        std::fs::write(&state_path, serde_json::to_string_pretty(&tr_state)?)?;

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

        let tag = if is_new_best { " [BEST]" } else { "" };
        println!(
            "Round {:>2}/{} | SP {:>5.1}s ({}g, {} smp, {:.1}t, spW:{:>4.1}%) | GPU {:>4.1}s (p:{:.3} bce:{:.3} z:{:.3} aux:{:.3} lr:{:.1e}) | Eval {:>4.1}s | Pol {:>4.1}% | AZ {:>4.1}% | tot {:>5.0}s{}",
            round,
            cfg.rounds,
            sp_sec,
            sp.completed,
            new_samples,
            sp.avg_turns,
            (sp.win_rates_by_arch.iter().sum::<f32>() / SOLO_V6_ARCHETYPE_COUNT as f32) * 100.0,
            gpu_sec,
            pl,
            bce,
            zm,
            aux,
            lr,
            eval_sec,
            (pol_w.iter().sum::<f32>() / SOLO_V6_ARCHETYPE_COUNT as f32) * 100.0,
            mean_az * 100.0,
            total_t0.elapsed().as_secs_f32(),
            tag
        );
        print_arch_line("  SP ", &sp.win_rates_by_arch);
        print_arch_line("  Pol", &pol_w);
        print_arch_line("  AZ ", &az_w);
        print_arch_line("  Br ", &oos_brier);
    }

    // Export second-half SWA checkpoint (`swa.slz`) averaged in f32 across final 4 rounds!
    let swa_start = (cfg.rounds / 2).max(1);
    let swa_rounds: Vec<usize> = (swa_start..=cfg.rounds)
        .rev()
        .take(4)
        .collect();
    let mut swa_nets = Vec::new();
    for r in &swa_rounds {
        let bpk = cfg.checkpoint_dir.join(format!("round-{r:02}.bpk"));
        if bpk.exists() {
            let m = SoloNet::new(&net_cfg, &Device::default()).load_file(&bpk);
            swa_nets.push(m.to_fast_net());
        }
    }
    if !swa_nets.is_empty() {
        let refs: Vec<&SoloFastNet> = swa_nets.iter().collect();
        let swa = SoloFastNet::average(&refs).map_err(|e| anyhow::anyhow!(e))?;
        write_slz_atomic(&swa, &swa_slz)?;
        println!(
            "=== Exported SWA ({} checkpoints: rounds {:?}) -> {} ===",
            swa_nets.len(),
            swa_rounds,
            swa_slz.display()
        );
    }
    Ok(())
}

fn print_arch_line(prefix: &str, vals: &[f32; SOLO_V6_ARCHETYPE_COUNT]) {
    print!("{prefix}:");
    for (i, name) in SOLO_V6_ARCHETYPE_NAMES.iter().enumerate() {
        print!(" {name}={:.2}", vals[i]);
    }
    println!();
}

struct PackedSoloBatch {
    batch_size: usize,
    k_pad: usize,
    pw_sum: f32,
    input_flat: Vec<f32>,
    action_flat: Vec<f32>,
    action_mask_flat: Vec<f32>,
    policy_target_flat: Vec<f32>,
    /// Packed `[B, 5]` scalar targets: `[policy_weight, z_target, win_target, prog_target, turns_target]`.
    scalars_flat: Vec<f32>,
}

fn bucket_for_k(k: usize) -> usize {
    if k <= K_BUCKET_CAPS[0] {
        0
    } else if k <= K_BUCKET_CAPS[1] {
        1
    } else if k <= K_BUCKET_CAPS[2] {
        2
    } else {
        3
    }
}

fn pack_bucketed_solo_batch(
    replay: &VecDeque<SoloTrainingSample>,
    all_buckets: &[Vec<usize>; 4],
    recent_buckets: Option<&[Vec<usize>; 4]>,
    batch_size: usize,
    rng: &mut StdRng,
) -> PackedSoloBatch {
    // 45% Small-K (<=8) / 55% Large-K (split proportionally across <=24, <=40, <=64 buckets!).
    let large_total: usize = all_buckets[1..].iter().map(Vec::len).sum();
    let bucket_idx = if !all_buckets[0].is_empty()
        && (large_total == 0 || rng.random_range(0.0f64..1.0f64) < 0.45)
    {
        0usize
    } else if large_total > 0 {
        let mut r = rng.random_range(0..large_total);
        let mut chosen = 3usize;
        for (b, bucket) in all_buckets.iter().enumerate().skip(1) {
            if r < bucket.len() {
                chosen = b;
                break;
            }
            r -= bucket.len();
        }
        chosen
    } else {
        0usize
    };

    let pool = &all_buckets[bucket_idx];
    let recent_pool = recent_buckets.map(|rb| &rb[bucket_idx]);
    let k_pad = K_BUCKET_CAPS[bucket_idx];
    let n_pool = pool.len();

    let mut input_flat = vec![0.0f32; batch_size * INPUT_DIM];
    let mut action_flat = vec![0.0f32; batch_size * k_pad * ACTION_DIM];
    let mut action_mask_flat = vec![0.0f32; batch_size * k_pad];
    let mut policy_target_flat = vec![0.0f32; batch_size * k_pad];
    let mut scalars_flat = vec![0.0f32; batch_size * 5];
    let mut pw_sum = 0.0f32;

    for b in 0..batch_size {
        // Round-0 warm-start (`recent_pool == None`): strictly UNIFORM sampling (zero tail skew!).
        // Self-play rounds (`recent_pool == Some(rp)`): scaled up to 40% fresh round / 60% replay
        // (guarded against oversampling tiny recent buckets!).
        let recent_prob = recent_pool.map_or(0.0, |rp| {
            if rp.len() < 16 {
                0.0
            } else {
                ((rp.len() as f64) / 32.0).min(1.0) * 0.40
            }
        });
        let sample_idx = if let Some(rp) = recent_pool
            && recent_prob > 0.0
            && rng.random_range(0.0f64..1.0f64) < recent_prob
        {
            rp[rng.random_range(0..rp.len())]
        } else if recent_pool.is_some() {
            let u: f64 = rng.random_range(0.0f64..1.0f64);
            let biased = 1.0 - (1.0 - u).powf(1.10);
            let p_idx = ((biased * n_pool as f64).floor() as usize).min(n_pool - 1);
            pool[p_idx]
        } else {
            pool[rng.random_range(0..n_pool)]
        };

        let s = &replay[sample_idx];
        input_flat[b * INPUT_DIM..(b + 1) * INPUT_DIM].copy_from_slice(&s.input_feat);

        let k = s.action_feats.len().min(k_pad);
        for a in 0..k {
            let off = (b * k_pad + a) * ACTION_DIM;
            action_flat[off..off + ACTION_DIM].copy_from_slice(&s.action_feats[a]);
            action_mask_flat[b * k_pad + a] = 1.0;
            policy_target_flat[b * k_pad + a] = s.policy_target[a];
        }
        let sb = b * 5;
        scalars_flat[sb] = s.policy_weight;
        scalars_flat[sb + 1] = s.z_target;
        scalars_flat[sb + 2] = s.win_target;
        scalars_flat[sb + 3] = s.prog_target;
        scalars_flat[sb + 4] = s.rem_turns_target;
        pw_sum += s.policy_weight;
    }

    PackedSoloBatch {
        batch_size,
        k_pad,
        pw_sum,
        input_flat,
        action_flat,
        action_mask_flat,
        policy_target_flat,
        scalars_flat,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_gpu_train_epoch(
    model: &mut SoloNet,
    optim: &mut ModuleOptimizer,
    replay: &VecDeque<SoloTrainingSample>,
    train_limit: usize,
    recent_start: Option<usize>,
    batch_size: usize,
    steps_run: usize,
    warmup_steps: usize,
    lr: f64,
    cosine_end_lr: Option<f64>,
    val_loss_weight: f32,
    ramp_aux: bool,
    device: &Device,
    rng: &mut StdRng,
) -> (f32, f32, f32, f32) {
    let limit = train_limit.min(replay.len());
    if steps_run == 0 || limit == 0 || batch_size == 0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let mut all_buckets: [Vec<usize>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut rec_buckets: [Vec<usize>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (i, s) in replay.iter().take(limit).enumerate() {
        let bi = bucket_for_k(s.action_feats.len());
        all_buckets[bi].push(i);
        if let Some(rs) = recent_start
            && i >= rs
        {
            rec_buckets[bi].push(i);
        }
    }
    let has_recent = recent_start.is_some();

    let seed_prefetch: u64 = rng.random();
    let (p_sum, bce_sum, z_sum, a_sum) = std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<PackedSoloBatch>(2);
        let all_ref = &all_buckets;
        let rec_ref = has_recent.then_some(&rec_buckets);
        scope.spawn(move || {
            let mut prng = StdRng::seed_from_u64(seed_prefetch);
            for _ in 0..steps_run {
                let batch = pack_bucketed_solo_batch(replay, all_ref, rec_ref, batch_size, &mut prng);
                if tx.send(batch).is_err() {
                    break;
                }
            }
        });

        let mut p_loss_sum = 0.0f32;
        let mut bce_loss_sum = 0.0f32;
        let mut z_mse_sum = 0.0f32;
        let mut aux_loss_sum = 0.0f32;
        let mut p_acc: Option<Tensor<1>> = None;
        let mut b_acc: Option<Tensor<1>> = None;
        let mut z_acc: Option<Tensor<1>> = None;
        let mut a_acc: Option<Tensor<1>> = None;

        for step_idx in 0..steps_run {
            let Ok(batch) = rx.recv() else {
                break;
            };
            let step_lr = if warmup_steps > 0 && step_idx < warmup_steps {
                lr * (0.05 + 0.95 * ((step_idx + 1) as f64 / warmup_steps as f64))
            } else if let Some(end_lr) = cosine_end_lr {
                let rem = steps_run.saturating_sub(warmup_steps).max(1) as f64;
                let prog = (step_idx.saturating_sub(warmup_steps) as f64 / rem).clamp(0.0, 1.0);
                end_lr + (lr - end_lr) * 0.5 * (1.0 + (std::f64::consts::PI * prog).cos())
            } else {
                lr
            };
            let aux_scale = if ramp_aux {
                ((step_idx + 1) as f32 / (steps_run.max(1) as f32)).clamp(0.05, 1.0)
            } else {
                1.0
            };

            let (pl, bce, zm, al) = train_step_packed(
                model,
                optim,
                &batch,
                step_lr,
                val_loss_weight,
                aux_scale,
                device,
            );
            p_acc = Some(match p_acc {
                Some(acc) => acc + pl.detach(),
                None => pl.detach(),
            });
            b_acc = Some(match b_acc {
                Some(acc) => acc + bce.detach(),
                None => bce.detach(),
            });
            z_acc = Some(match z_acc {
                Some(acc) => acc + zm.detach(),
                None => zm.detach(),
            });
            a_acc = Some(match a_acc {
                Some(acc) => acc + al.detach(),
                None => al.detach(),
            });

            // Sync Metal queue only every 32 steps!
            if (step_idx + 1) % 32 == 0 || step_idx + 1 == steps_run {
                if let Some(t) = p_acc.take() {
                    p_loss_sum += t.into_scalar::<f32>();
                }
                if let Some(t) = b_acc.take() {
                    bce_loss_sum += t.into_scalar::<f32>();
                }
                if let Some(t) = z_acc.take() {
                    z_mse_sum += t.into_scalar::<f32>();
                }
                if let Some(t) = a_acc.take() {
                    aux_loss_sum += t.into_scalar::<f32>();
                }
            }
        }
        (p_loss_sum, bce_loss_sum, z_mse_sum, aux_loss_sum)
    });

    let d = steps_run as f32;
    (p_sum / d, bce_sum / d, z_sum / d, a_sum / d)
}

fn train_step_packed(
    model: &mut SoloNet,
    optim: &mut ModuleOptimizer,
    batch: &PackedSoloBatch,
    lr: f64,
    val_loss_weight: f32,
    aux_scale: f32,
    device: &Device,
) -> (Tensor<1>, Tensor<1>, Tensor<1>, Tensor<1>) {
    let bs = batch.batch_size;
    let k_pad = batch.k_pad;

    let inputs_t =
        Tensor::<1>::from_floats(batch.input_flat.as_slice(), device).reshape([bs, INPUT_DIM]);
    let actions_t = Tensor::<1>::from_floats(batch.action_flat.as_slice(), device)
        .reshape([bs, k_pad, ACTION_DIM]);
    let action_mask_t = Tensor::<1>::from_floats(batch.action_mask_flat.as_slice(), device)
        .reshape([bs, k_pad]);
    let policy_target_t = Tensor::<1>::from_floats(batch.policy_target_flat.as_slice(), device)
        .reshape([bs, k_pad]);
    let scalars_t = Tensor::<1>::from_floats(batch.scalars_flat.as_slice(), device).reshape([bs, 5]);
    let policy_weight_t = scalars_t.clone().slice([0..bs, 0..1]);
    let z_target_t = scalars_t.clone().slice([0..bs, 1..2]);
    let win_target_t = scalars_t.clone().slice([0..bs, 2..3]);
    let prog_target_t = scalars_t.clone().slice([0..bs, 3..4]);
    let turns_target_t = scalars_t.slice([0..bs, 4..5]);

    let (val_z, pwin_logit, p_log_probs, aux_prog, aux_turns) =
        model.forward_train_with_aux(inputs_t, actions_t, action_mask_t);

    // 1. Policy KL/CE loss weighted by full-search policy mask
    let per_sample_p_loss = -(policy_target_t * p_log_probs).sum_dim(1);
    let p_loss = (per_sample_p_loss * policy_weight_t).sum() / batch.pw_sum.max(1.0);

    // 2. Exact numerically stable BCE-with-logits (zero uniform smoothing for calibrated walking_dead_frac!)
    //    max(l, 0) - l * y + ln(1 + exp(-|l|))
    let bce_loss = (pwin_logit.clone().clamp_min(0.0) - pwin_logit.clone() * win_target_t
        + (pwin_logit.abs().neg().exp() + 1.0).log())
    .mean();

    // 3. Plain MSE on bounded discontinuous z in [-1, +1] (proper for E[z|s]!)
    let z_diff = val_z - z_target_t;
    let z_mse = (z_diff.clone() * z_diff).mean();

    // 4. Training-only aux heads
    let prog_diff = aux_prog - prog_target_t;
    let prog_loss = (prog_diff.clone() * prog_diff).mean();
    let turns_diff = aux_turns - turns_target_t;
    let turns_loss = (turns_diff.clone() * turns_diff).mean();
    let aux_loss = prog_loss * 0.25 + turns_loss * 0.10;

    let total_loss = p_loss.clone()
        + (bce_loss.clone() + z_mse.clone() * 0.75) * val_loss_weight
        + aux_loss.clone() * aux_scale;

    let grads = total_loss.backward();
    let grads = GradientsParams::from_grads(grads, model);
    *model = optim.step(lr, model.clone(), grads);

    (p_loss, bce_loss, z_mse, aux_loss)
}
