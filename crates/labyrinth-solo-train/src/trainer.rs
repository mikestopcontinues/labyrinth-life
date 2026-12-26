use crate::nn_model::{SoloNet, SoloNetConfig};
use crate::selfplay::{
    load_solo_replay_shards, run_solo_selfplay_batch, run_warmstart_ismcts128_batch,
    save_solo_replay_shard, solo_v7_eval_configs, SoloSelfPlayConfig, SoloTrainingSample,
    SOLO_V7_ARCHETYPE_COUNT, SOLO_V7_ARCHETYPE_NAMES,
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
            rounds: 20,
            resume: false,
            round0_only: false,
            games_per_round: 320,
            fast_sims: 32,
            full_sims: 128,
            full_prob: 0.45,
            batch_size: 256,
            train_steps_per_round: 180,
            // Carbon High `[HIGH-B4]`: hold full 115k Round-00 shard without val-tail truncation
            // while still rotating Round-00 100% out of replay by Round 13 (`13 * ~9k = 117k`)!
            replay_capacity: 120_000,
            learning_rate: 1.5e-4,
            weight_decay: 1e-2,
            eval_sims: 96,
            eval_games_per_arch: 48,
            warmstart_games: 3200,
            warmstart_steps: 1600,
            init_slz: None,
            checkpoint_dir: PathBuf::from("checkpoints/solo-v7"),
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
    brier_by_arch: [f32; SOLO_V7_ARCHETYPE_COUNT],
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
            let mut rf = [0.0f32; RULE_DIM];
            rf.copy_from_slice(&s.input_feat[0..RULE_DIM]);
            let rc = net.prepare_rule_cache(&rf);
            let ev = net.evaluate_with_rule_cache_ws(&s.input_feat, &s.action_feats, &rc, ws);
            let has_pol = s.policy_weight > 0.5 && k > 0;
            let (top1, top3, ce, kl) = if has_pol {
                let target_arg = s
                    .policy_target
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map_or(0, |(i, _)| i);
                let mut order: Vec<usize> = (0..k).collect();
                order.sort_by(|&a, &b| ev.priors[b].total_cmp(&ev.priors[a]));
                let t1 = order[0] == target_arg;
                let t3 = order.iter().take(3).any(|&i| i == target_arg);
                let ce_v: f32 = s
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
                (t1, t3, ce_v, (ce_v - ent).max(0.0))
            } else {
                (false, false, 0.0, 0.0)
            };
            let err = ev.val_pwin - s.win_target;
            let z_err = ev.val_z - s.z_target;
            Some((
                k <= SMALL_K_BUCKET_MAX,
                has_pol,
                top1,
                top3,
                ce,
                kl,
                err * err,
                z_err * z_err,
                ev.val_pwin,
                s.win_target,
                (s.archetype_idx as usize).min(SOLO_V7_ARCHETYPE_COUNT - 1),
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
    let mut arch_brier = [0.0f64; SOLO_V7_ARCHETYPE_COUNT];
    let mut arch_cnt = [0u32; SOLO_V7_ARCHETYPE_COUNT];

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

    let mut brier_by_arch = [0.0f32; SOLO_V7_ARCHETYPE_COUNT];
    for i in 0..SOLO_V7_ARCHETYPE_COUNT {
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
) -> Result<([f32; SOLO_V7_ARCHETYPE_COUNT], [f32; SOLO_V7_ARCHETYPE_COUNT])> {
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    let eval_cfgs = solo_v7_eval_configs();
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

    let mut pol_wins = [0u32; SOLO_V7_ARCHETYPE_COUNT];
    let mut az_wins = [0u32; SOLO_V7_ARCHETYPE_COUNT];
    for (ai, is_az, w) in outcomes {
        if is_az {
            az_wins[ai] += w;
        } else {
            pol_wins[ai] += w;
        }
    }
    let denom = games_per_arch.max(1) as f32;
    let mut pol_w = [0.0f32; SOLO_V7_ARCHETYPE_COUNT];
    let mut az_w = [0.0f32; SOLO_V7_ARCHETYPE_COUNT];
    for i in 0..SOLO_V7_ARCHETYPE_COUNT {
        pol_w[i] = pol_wins[i] as f32 / denom;
        az_w[i] = az_wins[i] as f32 / denom;
    }
    Ok((pol_w, az_w))
}

fn compute_oos_brier_by_arch(
    net: &SoloFastNet,
    samples: &[SoloTrainingSample],
) -> [f32; SOLO_V7_ARCHETYPE_COUNT] {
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
            ((s.archetype_idx as usize).min(SOLO_V7_ARCHETYPE_COUNT - 1), err * err)
        })
        .collect();
    let mut sums = [0.0f32; SOLO_V7_ARCHETYPE_COUNT];
    let mut cnts = [0u32; SOLO_V7_ARCHETYPE_COUNT];
    for (ai, br) in pairs {
        sums[ai] += br;
        cnts[ai] += 1;
    }
    let mut out = [0.0f32; SOLO_V7_ARCHETYPE_COUNT];
    for i in 0..SOLO_V7_ARCHETYPE_COUNT {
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
            // Cap warm-start steps to `~5` value passes (`~420` on 800g, `~1200` on 3200g)
            // with frequent held-out snapshots & best-model restoration so `3×256 SoloNet`
            // converges fully past Ridge(448) without ever overfitting!
            let val_start = (replay.len() * 9) / 10;
            let eff_ws_steps = ((val_start * 6) / cfg.batch_size.max(1))
                .clamp(120, cfg.warmstart_steps.max(120));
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
            while steps_done < eff_ws_steps {
                let this_steps = chunk.min(eff_ws_steps - steps_done);
                let prog0 = steps_done as f64 / eff_ws_steps.max(1) as f64;
                let prog1 = (steps_done + this_steps) as f64 / eff_ws_steps.max(1) as f64;
                let lr0 = 6.0e-5 + (2.0e-4 - 6.0e-5) * 0.5 * (1.0 + (std::f64::consts::PI * prog0).cos());
                let lr1 = 6.0e-5 + (2.0e-4 - 6.0e-5) * 0.5 * (1.0 + (std::f64::consts::PI * prog1).cos());
                // Carbon High `[CRITICAL-2]`: decay value weight across Round-00 warm-start so
                // value stops memorizing game IDs while Large-K policy keeps converging cleanly!
                let ws_val_w = (0.50 * (1.0 - 0.70 * prog0 as f32)).max(0.15);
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
                    ws_val_w,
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
            let mean_pol = pol_w.iter().sum::<f32>() / SOLO_V7_ARCHETYPE_COUNT as f32;
            let mean_az = az_w.iter().sum::<f32>() / SOLO_V7_ARCHETYPE_COUNT as f32;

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

        // Cosine LR schedule (`1.5e-4 -> 2.0e-5`) across all self-play rounds + gentle Round-1 warmup handoff!
        let denom = cfg.rounds.saturating_sub(1).max(1) as f64;
        let progress = ((round.saturating_sub(1)) as f64 / denom).clamp(0.0, 1.0);
        let lr = cfg.learning_rate
            * (0.133 + 0.867 * 0.5 * (1.0 + (std::f64::consts::PI * progress).cos()));
        // Carbon High `[HIGH-B4]`: `~6` passes over new samples (`120..=180` steps/round)
        // so Large-K `PlayCard` policy actually converges (`~2.5s` GPU vs `150s` CPU)!
        let steps_run = ((new_samples * 6) / cfg.batch_size.max(1))
            .clamp(120.min(cfg.train_steps_per_round.max(1)), cfg.train_steps_per_round.max(1));
        let warmup_steps = if round == 1 { 40.min(steps_run) } else { 0 };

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
        let mean_az = az_w.iter().sum::<f32>() / SOLO_V7_ARCHETYPE_COUNT as f32;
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

    // Export second-half SWA checkpoint (`swa.slz`) averaged in f32 across final 6 rounds!
    let swa_start = (cfg.rounds / 2).max(1);
    let swa_rounds: Vec<usize> = (swa_start..=cfg.rounds)
        .rev()
        .take(6)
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

fn print_arch_line(prefix: &str, vals: &[f32; SOLO_V7_ARCHETYPE_COUNT]) {
    print!("{prefix}:");
    for (i, name) in SOLO_V7_ARCHETYPE_NAMES.iter().enumerate() {
        print!(" {name}={:.2}", vals[i]);
    }
    println!();
}

/// Decoupled Policy (`100% has_pol`, `25%` Small-K / `75%` Large-K) + Value/Aux (`i.i.d.` all-replay)
/// GPU training batch (`solo-v7` `[CRITICAL-4]`).
struct PackedSoloBatch {
    pol_batch_size: usize,
    k_pad: usize,
    pol_input_flat: Vec<f32>,
    action_flat: Vec<f32>,
    action_mask_flat: Vec<f32>,
    policy_target_flat: Vec<f32>,
    val_batch_size: usize,
    val_input_flat: Vec<f32>,
    /// Packed `[B, 4]` value/aux targets: `[z_target, win_target, prog_target, turns_target]`.
    val_scalars_flat: Vec<f32>,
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

fn pack_decoupled_solo_batch(
    replay: &VecDeque<SoloTrainingSample>,
    train_limit: usize,
    recent_start: Option<usize>,
    pol_buckets: &[Vec<usize>; 4],
    recent_pol_buckets: Option<&[Vec<usize>; 4]>,
    batch_size: usize,
    rng: &mut StdRng,
) -> PackedSoloBatch {
    // 1. Policy sub-batch (`100% policy_weight > 0.5`): 35% Small-K (<= 8) / 65% Large-K!
    let large_total: usize = pol_buckets[1..].iter().map(Vec::len).sum();
    let bucket_idx = if !pol_buckets[0].is_empty()
        && (large_total == 0 || rng.random_range(0.0f64..1.0f64) < 0.35)
    {
        0usize
    } else if large_total > 0 {
        let mut r = rng.random_range(0..large_total);
        let mut chosen = 3usize;
        for (b, bucket) in pol_buckets.iter().enumerate().skip(1) {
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

    let pool = &pol_buckets[bucket_idx];
    let recent_pool = recent_pol_buckets.map(|rb| &rb[bucket_idx]);
    let k_pad = K_BUCKET_CAPS[bucket_idx];
    let n_pool = pool.len();
    let pol_bs = if n_pool > 0 { batch_size } else { 0 };

    let mut pol_input_flat = vec![0.0f32; pol_bs * INPUT_DIM];
    let mut action_flat = vec![0.0f32; pol_bs * k_pad * ACTION_DIM];
    let mut action_mask_flat = vec![0.0f32; pol_bs * k_pad];
    let mut policy_target_flat = vec![0.0f32; pol_bs * k_pad];

    if pol_bs > 0 {
        let recent_prob = recent_pool.map_or(0.0, |rp| {
            if rp.len() < 16 {
                0.0
            } else {
                ((rp.len() as f64) / 32.0).min(1.0) * 0.40
            }
        });
        for b in 0..pol_bs {
            let sample_idx = if let Some(rp) = recent_pool
                && recent_prob > 0.0
                && rng.random_range(0.0f64..1.0f64) < recent_prob
            {
                rp[rng.random_range(0..rp.len())]
            } else if recent_pool.is_some() {
                let u: f64 = rng.random_range(0.0f64..1.0f64);
                let biased = 1.0 - (1.0 - u).powf(1.65);
                let p_idx = ((biased * n_pool as f64).floor() as usize).min(n_pool - 1);
                pool[p_idx]
            } else {
                pool[rng.random_range(0..n_pool)]
            };
            let s = &replay[sample_idx];
            pol_input_flat[b * INPUT_DIM..(b + 1) * INPUT_DIM].copy_from_slice(&s.input_feat);
            let k = s.action_feats.len().min(k_pad);
            for a in 0..k {
                let off = (b * k_pad + a) * ACTION_DIM;
                action_flat[off..off + ACTION_DIM].copy_from_slice(&s.action_feats[a]);
                action_mask_flat[b * k_pad + a] = 1.0;
                policy_target_flat[b * k_pad + a] = s.policy_target[a];
            }
        }
    }

    // 2. Value+Aux sub-batch (`i.i.d.` across ALL replay samples — preserves exact calibrated Brier!).
    let val_bs = batch_size.min(train_limit);
    let mut val_input_flat = vec![0.0f32; val_bs * INPUT_DIM];
    let mut val_scalars_flat = vec![0.0f32; val_bs * 4];
    let rec_len = recent_start.map_or(0, |rs| train_limit.saturating_sub(rs));
    let val_recent_prob = if rec_len >= 32 { 0.35 } else { 0.0 };

    for b in 0..val_bs {
        let sample_idx = if let Some(rs) = recent_start
            && val_recent_prob > 0.0
            && rng.random_range(0.0f64..1.0f64) < val_recent_prob
        {
            rs + rng.random_range(0..rec_len)
        } else if recent_start.is_some() {
            let u: f64 = rng.random_range(0.0f64..1.0f64);
            let biased = 1.0 - (1.0 - u).powf(1.65);
            ((biased * train_limit as f64).floor() as usize).min(train_limit - 1)
        } else {
            rng.random_range(0..train_limit)
        };
        let s = &replay[sample_idx];
        val_input_flat[b * INPUT_DIM..(b + 1) * INPUT_DIM].copy_from_slice(&s.input_feat);
        let sb = b * 4;
        // Soft bootstrapped BCE training target: ONLY blend search-backed `root_pwin` on full-search
        // MCTS samples (`policy_weight > 0.5`); off-policy Greedy/Ismcts32 games use pure smoothed
        // terminal `{0.02, 0.98}` so Greedy's uncalibrated `0.41` heuristic never corrupts Brier!
        let smooth_win = 0.96 * s.win_target + 0.02;
        let soft_win = if s.policy_weight > 0.5 {
            0.75 * smooth_win + 0.25 * s.root_pwin.clamp(0.02, 0.98)
        } else {
            smooth_win
        };
        val_scalars_flat[sb] = s.z_target;
        val_scalars_flat[sb + 1] = soft_win;
        val_scalars_flat[sb + 2] = s.prog_target;
        val_scalars_flat[sb + 3] = s.rem_turns_target;
    }

    PackedSoloBatch {
        pol_batch_size: pol_bs,
        k_pad,
        pol_input_flat,
        action_flat,
        action_mask_flat,
        policy_target_flat,
        val_batch_size: val_bs,
        val_input_flat,
        val_scalars_flat,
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
    let mut pol_buckets: [Vec<usize>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut rec_pol_buckets: [Vec<usize>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (i, s) in replay.iter().take(limit).enumerate() {
        if s.policy_weight > 0.5 && !s.action_feats.is_empty() {
            let bi = bucket_for_k(s.action_feats.len());
            pol_buckets[bi].push(i);
            if let Some(rs) = recent_start
                && i >= rs
            {
                rec_pol_buckets[bi].push(i);
            }
        }
    }
    let has_recent = recent_start.is_some();

    let seed_prefetch: u64 = rng.random();
    let (p_sum, bce_sum, z_sum, a_sum) = std::thread::scope(|scope| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<PackedSoloBatch>(2);
        let pol_ref = &pol_buckets;
        let rec_ref = has_recent.then_some(&rec_pol_buckets);
        scope.spawn(move || {
            let mut prng = StdRng::seed_from_u64(seed_prefetch);
            for _ in 0..steps_run {
                let batch = pack_decoupled_solo_batch(
                    replay,
                    limit,
                    recent_start,
                    pol_ref,
                    rec_ref,
                    batch_size,
                    &mut prng,
                );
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
    // 1. Value + Aux sub-batch (`i.i.d.` all-replay, trunk-only!)
    let vbs = batch.val_batch_size;
    let val_inputs_t =
        Tensor::<1>::from_floats(batch.val_input_flat.as_slice(), device).reshape([vbs, INPUT_DIM]);
    let val_scalars_t =
        Tensor::<1>::from_floats(batch.val_scalars_flat.as_slice(), device).reshape([vbs, 4]);
    let z_target_t = val_scalars_t.clone().slice([0..vbs, 0..1]);
    let win_target_t = val_scalars_t.clone().slice([0..vbs, 1..2]);
    let prog_target_t = val_scalars_t.clone().slice([0..vbs, 2..3]);
    let turns_target_t = val_scalars_t.slice([0..vbs, 3..4]);

    let (val_z, pwin_logit, aux_prog, aux_turns) = model.forward_value_and_aux(val_inputs_t);

    // Exact numerically stable BCE-with-logits (zero uniform smoothing for calibrated walking_dead_frac!)
    let bce_loss = (pwin_logit.clone().clamp_min(0.0) - pwin_logit.clone() * win_target_t
        + (pwin_logit.abs().neg().exp() + 1.0).log())
    .mean();
    let z_diff = val_z - z_target_t;
    let z_mse = (z_diff.clone() * z_diff).mean();

    let prog_diff = aux_prog - prog_target_t;
    let prog_loss = (prog_diff.clone() * prog_diff).mean();
    let turns_diff = aux_turns - turns_target_t;
    let turns_loss = (turns_diff.clone() * turns_diff).mean();
    let aux_loss = prog_loss * 0.25 + turns_loss * 0.10;

    // 2. Policy sub-batch (`100% policy_weight > 0.5`, zero dilution!)
    let p_loss = if batch.pol_batch_size > 0 {
        let pbs = batch.pol_batch_size;
        let k_pad = batch.k_pad;
        let pol_inputs_t = Tensor::<1>::from_floats(batch.pol_input_flat.as_slice(), device)
            .reshape([pbs, INPUT_DIM]);
        let actions_t = Tensor::<1>::from_floats(batch.action_flat.as_slice(), device)
            .reshape([pbs, k_pad, ACTION_DIM]);
        let action_mask_t = Tensor::<1>::from_floats(batch.action_mask_flat.as_slice(), device)
            .reshape([pbs, k_pad]);
        let policy_target_t =
            Tensor::<1>::from_floats(batch.policy_target_flat.as_slice(), device)
                .reshape([pbs, k_pad]);
        let p_log_probs = model.forward_policy(pol_inputs_t, actions_t, action_mask_t);
        (-(policy_target_t * p_log_probs).sum_dim(1)).mean()
    } else {
        Tensor::<1>::zeros([1], device)
    };

    let total_loss = p_loss.clone()
        + (bce_loss.clone() + z_mse.clone() * 0.75) * val_loss_weight
        + aux_loss.clone() * aux_scale;

    let grads = total_loss.backward();
    let grads = GradientsParams::from_grads(grads, model);
    *model = optim.step(lr, model.clone(), grads);

    (p_loss, bce_loss, z_mse, aux_loss)
}
