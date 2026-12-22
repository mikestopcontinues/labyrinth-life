use crate::eval::{evaluate_round_suite, measure_network_health, RoundEvalReport};
use crate::model::{FastNet, LabyrinthNet, LabyrinthNetConfig};
use crate::selfplay::{
    load_replay_shards, run_expert_warmstart_batch, run_self_play_batch, save_replay_slice,
    SelfPlayConfig, TrainingSample,
};
use rayon::prelude::*;
use burn::grad_clipping::GradientClippingConfig;
use burn::module::Module;
use burn::optim::{AdamWConfig, GradientsParams, ModuleOptimizer};
use burn::prelude::*;
use labyrinth_ai::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, STATE_DIM};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct TrainConfig {
    /// Minimum/target number of rounds to train (e.g., `10` for Round 0 -> Round 10).
    pub rounds: usize,
    /// Optional upper bound when `--stop-on-plateau` is enabled to keep pushing until saturation.
    pub max_rounds: usize,
    pub stop_on_plateau: bool,
    pub plateau_min_gain_elo: f32,
    pub plateau_patience: usize,
    pub resume: bool,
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
    pub eval_games: usize,
    pub checkpoint_dir: PathBuf,
    /// Optional Burn `.bpk` checkpoint to initialize Round 00 weights from (with a fresh replay buffer).
    pub init_checkpoint: Option<PathBuf>,
    /// `0` by default for pure emergent strategy (Tabula Rasa from Round 0).
    pub warmstart_games: usize,
    pub warmstart_steps: usize,
}

impl Default for TrainConfig {
    fn default() -> Self {
        Self {
            rounds: 12,
            max_rounds: 24,
            stop_on_plateau: false,
            plateau_min_gain_elo: 15.0,
            plateau_patience: 2,
            resume: false,
            games_per_round: 200,
            fast_sims: 24,
            full_sims: 200,
            full_prob: 0.35,
            batch_size: 256,
            train_steps_per_round: 220,
            replay_capacity: 240_000,
            learning_rate: 1.6e-4,
            weight_decay: 1e-3,
            eval_sims: 48,
            eval_games: 20,
            checkpoint_dir: PathBuf::from("checkpoints/generalist-v7-film"),
            init_checkpoint: None,
            warmstart_games: 0,
            warmstart_steps: 400,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TrainingState {
    completed_round: usize,
    best_round: usize,
    best_combined_elo: f32,
    plateau_streak: usize,
    total_games_played: usize,
    total_samples_seen: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RoundMetricsRecord {
    round: usize,
    games_this_round: usize,
    completed_games: usize,
    new_samples: usize,
    full_policy_samples: usize,
    replay_size: usize,
    avg_turns: f32,
    sd_rate: f32,
    v_loss: f32,
    p_loss: f32,
    aux_loss: f32,
    lr: f64,
    sp_sec: f32,
    gpu_sec: f32,
    eval_sec: f32,
    is_new_best: bool,
    eval: RoundEvalReport,
}

pub fn save_checkpoint(model: &LabyrinthNet, path: &Path) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create checkpoint dir");
    }
    model
        .clone()
        .save_file(path)
        .expect("save burnpack checkpoint");
}

pub fn load_fast_net_from_checkpoint(path: &Path) -> FastNet {
    if path.extension().and_then(|e| e.to_str()) == Some("laz") {
        let bytes = std::fs::read(path).expect("read LAZ3 file");
        return FastNet::from_bytes(&bytes).expect("parse LAZ3 weights");
    }
    let device = Device::default();
    let cfg = LabyrinthNetConfig::new();
    let model = LabyrinthNet::new(&cfg, &device).load_file(path);
    model.to_fast_net()
}

fn load_league_checkpoints(dir: &Path, up_to_round: usize, round: usize) -> Vec<FastNet> {
    let mut nets = Vec::new();
    // Sample 2 historical checkpoints per round (latest + rotating older anchor) so self-play
    // maintains full historical opponent diversity across rounds while keeping <= 3 simultaneous
    // Metal models in SLC (2.5x larger per-model GPU batches, zero SLC weight thrashing!).
    let mut picked: Vec<usize> = Vec::with_capacity(2);
    picked.push(up_to_round);
    if up_to_round > 0 {
        let older_idx = round % up_to_round;
        if older_idx != up_to_round {
            picked.push(older_idx);
        }
    }
    for r in picked {
        let p = dir.join(format!("round-{r:02}.bpk"));
        if p.exists() {
            nets.push(load_fast_net_from_checkpoint(&p));
        }
    }
    nets
}

fn append_metrics_jsonl(path: &Path, rec: &RoundMetricsRecord) {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open metrics.jsonl");
    let line = serde_json::to_string(rec).expect("serialize metrics");
    writeln!(file, "{line}").expect("write metrics.jsonl");
}

pub fn run_training(cfg: &TrainConfig) {
    std::fs::create_dir_all(&cfg.checkpoint_dir).expect("create checkpoint dir");

    let state_path = cfg.checkpoint_dir.join("state.json");
    let replay_path = cfg.checkpoint_dir.join("replay.bin");
    let metrics_path = cfg.checkpoint_dir.join("metrics.jsonl");
    let best_bpk = cfg.checkpoint_dir.join("best.bpk");
    let best_laz = cfg.checkpoint_dir.join("best.laz");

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

    let start_round = if cfg.resume && state_path.exists() {
        let raw = std::fs::read_to_string(&state_path).expect("read state.json");
        tr_state = serde_json::from_str(&raw).expect("parse state.json");
        let latest_ckpt = cfg
            .checkpoint_dir
            .join(format!("round-{:02}.bpk", tr_state.completed_round));
        assert!(
            latest_ckpt.exists(),
            "Resume requested but {} not found",
            latest_ckpt.display()
        );
        model = model.load_file(&latest_ckpt);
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
            Err(e) => println!("Warning: could not load replay shards ({e}); starting fresh buffer"),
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
        assert!(
            !has_existing_run,
            "Refusing to start a fresh training run in non-empty {} (found state.json or replay-r*.lrb). Pass --resume or choose a fresh --checkpoint-dir.",
            cfg.checkpoint_dir.display()
        );
        // Fresh Round 0 initialization (supports both native Burn .bpk and cross-version .laz warm-start)!
        if let Some(ref init_path) = cfg.init_checkpoint {
            if init_path.extension().and_then(|e| e.to_str()) == Some("laz") {
                println!(
                    "Warm-starting Round 00 Burn weights directly from LAZ4 {} (zeroing reclaimed v10 FiLM + hijack input columns)...",
                    init_path.display()
                );
                let bytes = std::fs::read(init_path).expect("read init LAZ checkpoint");
                let mut init_fast = FastNet::from_bytes(&bytes).expect("parse init LAZ weights");
                zero_v10_reclaimed_warmstart_columns(&mut init_fast);
                model = model.load_from_fast_net(&init_fast, &device);
            } else {
                println!(
                    "Initializing Round 00 weights from {} (fresh replay buffer)...",
                    init_path.display()
                );
                model = model.load_file(init_path);
            }
        }
        let r0_path = cfg.checkpoint_dir.join("round-00.bpk");
        save_checkpoint(&model, &r0_path);

        // Optional supervised warm-start (default 0 = pure emergent Tabula Rasa)
        let mut rng_ws = StdRng::seed_from_u64(42);
        if cfg.warmstart_games > 0 {
            let ws_t0 = Instant::now();
            let ws = run_expert_warmstart_batch(cfg.warmstart_games, 0.35, 0.35);
            for s in ws.samples {
                if replay.len() >= cfg.replay_capacity {
                    replay.pop_front();
                }
                replay.push_back(s);
            }
            for step in 0..cfg.warmstart_steps {
                let lr = cfg.learning_rate
                    * (0.2 + 0.8 * (1.0 - (step as f64) / (cfg.warmstart_steps.max(1) as f64)));
                let _ = train_step(
                    &mut model,
                    &mut optim,
                    &replay,
                    cfg.batch_size.min(replay.len()),
                    lr,
                    1.0,
                    &device,
                    &mut rng_ws,
                );
            }
            save_checkpoint(&model, &r0_path);
            println!(
                "Round 00 SL Warm-Start complete in {:.1}s ({} games)",
                ws_t0.elapsed().as_secs_f32(),
                ws.games
            );
        }

        // Evaluate Round 00 baseline so the Elo curve starts from true Round 0!
        let eval_t0 = Instant::now();
        let r0_fast = model.to_fast_net();
        let r0_eval = evaluate_round_suite(&r0_fast, None, cfg.eval_sims, cfg.eval_games);
        let eval_sec = eval_t0.elapsed().as_secs_f32();
        tr_state.best_round = 0;
        tr_state.best_combined_elo = r0_eval.combined_elo;
        save_checkpoint(&model, &best_bpk);
        std::fs::write(&best_laz, r0_fast.to_bytes()).expect("write best.laz");
        std::fs::write(
            &state_path,
            serde_json::to_string_pretty(&tr_state).expect("serialize train state"),
        )
            .expect("write state.json");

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
        );

        println!(
            "Round 00 (Tabula Rasa baseline) | Eval {:>4.1}s | Canon Elo {:>5.0} (2P E:{:>4.0}% M:{:>4.0}% H:{:>4.0}% | 4P M:{:>4.0}% H:{:>4.0}%) | OOD Elo {:>5.0} (SubA:{:>4.0}% SubB:{:>4.0}% PM:{:>4.0}%) | Combined {:>5.0} [BEST]",
            eval_sec,
            r0_eval.canon_elo,
            r0_eval.canon_2p_vs_easy * 100.0,
            r0_eval.canon_2p_vs_med * 100.0,
            r0_eval.canon_2p_vs_hard * 100.0,
            r0_eval.canon_4p_vs_med * 100.0,
            r0_eval.canon_4p_vs_hard * 100.0,
            r0_eval.ood_elo,
            r0_eval.ood_sub_a_2p_vs_hard * 100.0,
            r0_eval.ood_sub_b_2p_vs_hard * 100.0,
            r0_eval.ood_playmat_3p_vs_hard * 100.0,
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
        "=== Burn 0.22.1 Metal/WGPU AlphaZero v8 (6x512 FiLM-ResNet + 4H Action-Attention + Metal GPU Batched Self-Play, LAZ4 f16) ===\n\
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
            load_league_checkpoints(&cfg.checkpoint_dir, round - 1, round)
        } else {
            Vec::new()
        };

        // 1. Parallel Rayon Self-Play
        let sp_t0 = Instant::now();
        let fast_net = model.to_fast_net();
        let sp = run_self_play_batch(&fast_net, &league, round, &sp_cfg);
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
                    .reduce(|| (0.0f32, 0.0f32, 0usize), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2))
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
        // Scale optimization steps proportionally to replay buffer size so Round 1 never overfits
        // a small 1-round buffer, and apply linear LR warmup on Round 1 when warm-starting!
        let max_steps_for_buf = ((replay.len() / cfg.batch_size.max(1)) * 3 / 4).max(80);
        let steps_run = if replay.len() >= cfg.batch_size {
            cfg.train_steps_per_round.min(max_steps_for_buf)
        } else {
            (cfg.train_steps_per_round / 2).max(16)
        };
        let warmup_steps = if round == 1 && cfg.init_checkpoint.is_some() {
            60usize
        } else {
            0usize
        };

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
        );
        let gpu_sec = tr_t0.elapsed().as_secs_f32();

        // Save round checkpoint immediately (crash-safe resumability; replay shard already persisted!)
        let round_ckpt = cfg.checkpoint_dir.join(format!("round-{round:02}.bpk"));
        save_checkpoint(&model, &round_ckpt);

        // 3. Export round LAZ4 immediately (for staged Gen-1 playtesting / early-abort screening) & evaluate
        let eval_t0 = Instant::now();
        let new_fast = model.to_fast_net();
        let round_laz_bytes = new_fast.to_bytes();
        let round_laz = cfg.checkpoint_dir.join(format!("round-{round:02}.laz"));
        std::fs::write(&round_laz, &round_laz_bytes).expect("write round LAZ4");
        if round == 2 {
            let gen1_laz = cfg.checkpoint_dir.join("gen1.laz");
            std::fs::write(&gen1_laz, &round_laz_bytes).expect("write gen1.laz");
            println!("  >>> Exported Staged Gen-1 model -> {}", gen1_laz.display());
        }
        let (norm_ent, max_p, v_spread) = measure_network_health(&new_fast);
        let prev_best_net = if best_bpk.exists() {
            Some(load_fast_net_from_checkpoint(&best_bpk))
        } else {
            None
        };
        let eval = evaluate_round_suite(&new_fast, prev_best_net.as_ref(), cfg.eval_sims, cfg.eval_games);
        let eval_sec = eval_t0.elapsed().as_secs_f32();

        let elo_gain = eval.combined_elo - tr_state.best_combined_elo;
        let is_new_best = eval.combined_elo > tr_state.best_combined_elo;
        if is_new_best {
            tr_state.best_round = round;
            tr_state.best_combined_elo = eval.combined_elo;
            save_checkpoint(&model, &best_bpk);
            std::fs::write(&best_laz, &round_laz_bytes).expect("write best.laz");
        }
        if elo_gain >= cfg.plateau_min_gain_elo {
            tr_state.plateau_streak = 0;
        } else {
            tr_state.plateau_streak += 1;
        }
        tr_state.completed_round = round;
        std::fs::write(
            &state_path,
            serde_json::to_string_pretty(&tr_state).expect("serialize train state"),
        )
            .expect("write state.json");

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
        );

        let best_tag = if is_new_best { " [NEW BEST]" } else { "" };
        let prev_str = eval
            .vs_prev_best_2p.map_or_else(|| "  -- ".to_string(), |w| format!("{:>4.0}%", w * 100.0));

        println!(
            "Round {:>2}/{} | SP {:>5.1}s ({}g, {} smp, {} pol, {:.1}t) | OOS (v:{:.3} br:{:.3}) | GPU {:>4.1}s (v:{:.3} p:{:.3} aux:{:.3} lr:{:.1e} H:{:.2} maxP:{:.2} |V|:{:.2}) | \
             Eval {:>4.1}s | Canon {:>4.0} (2P E:{:>3.0}% M:{:>3.0}% H:{:>3.0}% Prev:{}) | \
             OOD {:>4.0} (SubA:{:>3.0}% SubB:{:>3.0}% PM:{:>3.0}%) | Comb {:>4.0} (Δ{:>+4.0}, plat {}/{}) | tot {:>5.0}s{}",
            round,
            target_end_round,
            sp_sec,
            sp.completed,
            new_samples,
            sp.full_policy_samples,
            sp.avg_turns,
            val_v_loss,
            val_brier,
            gpu_sec,
            avg_vl,
            avg_pl,
            avg_al,
            lr,
            norm_ent,
            max_p,
            v_spread,
            eval_sec,
            eval.canon_elo,
            eval.canon_2p_vs_easy * 100.0,
            eval.canon_2p_vs_med * 100.0,
            eval.canon_2p_vs_hard * 100.0,
            prev_str,
            eval.ood_elo,
            eval.ood_sub_a_2p_vs_hard * 100.0,
            eval.ood_sub_b_2p_vs_hard * 100.0,
            eval.ood_playmat_3p_vs_hard * 100.0,
            eval.combined_elo,
            elo_gain,
            tr_state.plateau_streak,
            cfg.plateau_patience,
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
}

struct PackedBatch {
    batch_size: usize,
    k_pad: usize,
    pw_sum: f32,
    state_flat: Vec<f32>,
    action_flat: Vec<f32>,
    action_mask_flat: Vec<f32>,
    policy_target_flat: Vec<f32>,
    policy_weight_flat: Vec<f32>,
    player_mask_flat: Vec<f32>,
    value_target_flat: Vec<f32>,
    rank_target_flat: Vec<f32>,
    margin_target_flat: Vec<f32>,
    turns_target_flat: Vec<f32>,
}

const SMALL_K_BUCKET_MAX: usize = 12;

fn pack_bucketed_batch(
    replay: &VecDeque<TrainingSample>,
    small_indices: &[usize],
    large_indices: &[usize],
    batch_size: usize,
    rng: &mut StdRng,
) -> PackedBatch {
    let total = (small_indices.len() + large_indices.len()).max(1);
    let p_small = (small_indices.len() as f64) / (total as f64);
    let use_small = !small_indices.is_empty()
        && (large_indices.is_empty() || rng.random_range(0.0f64..1.0f64) < p_small);
    let pool = if use_small { small_indices } else { large_indices };
    let k_pad = if use_small {
        SMALL_K_BUCKET_MAX
    } else {
        MAX_CANDIDATE_ACTIONS
    };

    let n_pool = pool.len();
    let mut state_flat = vec![0.0f32; batch_size * STATE_DIM];
    let mut action_flat = vec![0.0f32; batch_size * k_pad * ACTION_DIM];
    let mut action_mask_flat = vec![0.0f32; batch_size * k_pad];
    let mut policy_target_flat = vec![0.0f32; batch_size * k_pad];
    let mut policy_weight_flat = vec![0.0f32; batch_size];
    let mut player_mask_flat = vec![0.0f32; batch_size * MAX_PLAYERS];
    let mut value_target_flat = vec![0.0f32; batch_size * MAX_PLAYERS];
    let mut rank_target_flat = vec![0.0f32; batch_size * MAX_PLAYERS];
    let mut margin_target_flat = vec![0.0f32; batch_size * MAX_PLAYERS];
    let mut turns_target_flat = vec![0.0f32; batch_size];

    let mut pw_sum = 0.0f32;
    for b in 0..batch_size {
        // Mild recency bias (1.10) preserved within each K-bucket (indices are ascending in time!)
        let u: f64 = rng.random_range(0.0f64..1.0f64);
        let biased = 1.0 - (1.0 - u).powf(1.10);
        let p_idx = ((biased * (n_pool as f64)).floor() as usize).min(n_pool - 1);
        let s = &replay[pool[p_idx]];
        state_flat[b * STATE_DIM..(b + 1) * STATE_DIM].copy_from_slice(&s.state_feat);

        let k = s.action_feats.len().min(k_pad);
        for a in 0..k {
            let off = (b * k_pad + a) * ACTION_DIM;
            action_flat[off..off + ACTION_DIM].copy_from_slice(&s.action_feats[a]);
            action_mask_flat[b * k_pad + a] = 1.0;
            policy_target_flat[b * k_pad + a] = s.visit_policy[a];
        }
        policy_weight_flat[b] = s.policy_weight;
        pw_sum += s.policy_weight;

        for p in 0..s.player_count {
            player_mask_flat[b * MAX_PLAYERS + p] = 1.0;
            value_target_flat[b * MAX_PLAYERS + p] = s.ego_value_target[p];
            rank_target_flat[b * MAX_PLAYERS + p] = s.ego_rank_target[p];
            margin_target_flat[b * MAX_PLAYERS + p] = s.ego_margin_target[p];
        }
        turns_target_flat[b] = s.rem_turns_target;
    }

    PackedBatch {
        batch_size,
        k_pad,
        pw_sum,
        state_flat,
        action_flat,
        action_mask_flat,
        policy_target_flat,
        policy_weight_flat,
        player_mask_flat,
        value_target_flat,
        rank_target_flat,
        margin_target_flat,
        turns_target_flat,
    }
}

/// Runs a full Metal GPU optimization epoch with:
/// 1. Unbiased 2-bucket `K` batching (`K <= 12` vs `K <= 64`, ~3x fewer action-attention FLOPs!)
/// 2. Background CPU batch prefetch thread overlapping packing with GPU backprop
/// 3. Pipelined loss accumulation synced only every 32 steps (zero per-step Metal stall!)
#[allow(clippy::too_many_arguments)]
fn run_gpu_train_epoch(
    model: &mut LabyrinthNet,
    optim: &mut ModuleOptimizer,
    replay: &VecDeque<TrainingSample>,
    batch_size: usize,
    steps_run: usize,
    warmup_steps: usize,
    lr: f64,
    ramp_aux: bool,
    device: &Device,
    rng: &mut StdRng,
) -> (f32, f32, f32) {
    if steps_run == 0 || replay.is_empty() || batch_size == 0 {
        return (0.0, 0.0, 0.0);
    }
    let mut small_indices = Vec::with_capacity(replay.len());
    let mut large_indices = Vec::with_capacity(replay.len() / 2);
    for (i, s) in replay.iter().enumerate() {
        if s.action_feats.len() <= SMALL_K_BUCKET_MAX {
            small_indices.push(i);
        } else {
            large_indices.push(i);
        }
    }

    let seed_prefetch: u64 = rng.random();

    let (v_sum, p_sum, a_sum) = std::thread::scope(|scope| {
        // Channel created INSIDE `thread::scope` so if `train_step_packed` ever panics, `rx` drops
        // before `scope` joins the prefetch worker, unblocking `tx.send()` immediately (no deadlock!).
        let (tx, rx) = std::sync::mpsc::sync_channel::<PackedBatch>(2);
        let small_ref = &small_indices;
        let large_ref = &large_indices;
        scope.spawn(move || {
            let mut prng = StdRng::seed_from_u64(seed_prefetch);
            for _ in 0..steps_run {
                let batch = pack_bucketed_batch(replay, small_ref, large_ref, batch_size, &mut prng);
                if tx.send(batch).is_err() {
                    break;
                }
            }
        });

        let mut v_loss_sum = 0.0f32;
        let mut p_loss_sum = 0.0f32;
        let mut aux_loss_sum = 0.0f32;
        let mut v_acc: Option<Tensor<1>> = None;
        let mut p_acc: Option<Tensor<1>> = None;
        let mut a_acc: Option<Tensor<1>> = None;

        for step_idx in 0..steps_run {
            let batch = rx.recv().expect("prefetch batch");
            let step_lr = if warmup_steps > 0 && step_idx < warmup_steps {
                lr * (0.05 + 0.95 * ((step_idx + 1) as f64 / warmup_steps as f64))
            } else {
                lr
            };
            let aux_scale = if ramp_aux {
                ((step_idx + 1) as f32 / (steps_run.max(1) as f32)).clamp(0.05, 1.0)
            } else {
                1.0
            };

            let (vl_t, pl_t, al_t) =
                train_step_packed(model, optim, &batch, step_lr, aux_scale, device);
            let vl_d = vl_t.detach();
            let pl_d = pl_t.detach();
            let al_d = al_t.detach();
            v_acc = Some(match v_acc {
                Some(acc) => acc + vl_d,
                None => vl_d,
            });
            p_acc = Some(match p_acc {
                Some(acc) => acc + pl_d,
                None => pl_d,
            });
            a_acc = Some(match a_acc {
                Some(acc) => acc + al_d,
                None => al_d,
            });

            // Sync Metal queue only every 32 steps (and at epoch end) instead of stalling every step!
            if (step_idx + 1) % 32 == 0 || step_idx + 1 == steps_run {
                if let Some(t) = v_acc.take() {
                    v_loss_sum += t.into_scalar::<f32>();
                }
                if let Some(t) = p_acc.take() {
                    p_loss_sum += t.into_scalar::<f32>();
                }
                if let Some(t) = a_acc.take() {
                    aux_loss_sum += t.into_scalar::<f32>();
                }
            }
        }
        (v_loss_sum, p_loss_sum, aux_loss_sum)
    });

    let d = steps_run as f32;
    (v_sum / d, p_sum / d, a_sum / d)
}

fn train_step_packed(
    model: &mut LabyrinthNet,
    optim: &mut ModuleOptimizer,
    batch: &PackedBatch,
    lr: f64,
    aux_scale: f32,
    device: &Device,
) -> (Tensor<1>, Tensor<1>, Tensor<1>) {
    let bs = batch.batch_size;
    let k_pad = batch.k_pad;

    let states_t = Tensor::<1>::from_floats(batch.state_flat.as_slice(), device)
        .reshape([bs, STATE_DIM]);
    let actions_t = Tensor::<1>::from_floats(batch.action_flat.as_slice(), device)
        .reshape([bs, k_pad, ACTION_DIM]);
    let action_mask_t = Tensor::<1>::from_floats(batch.action_mask_flat.as_slice(), device)
        .reshape([bs, k_pad]);
    let policy_target_t = Tensor::<1>::from_floats(batch.policy_target_flat.as_slice(), device)
        .reshape([bs, k_pad]);
    let policy_weight_t = Tensor::<1>::from_floats(batch.policy_weight_flat.as_slice(), device)
        .reshape([bs, 1]);
    let player_mask_t = Tensor::<1>::from_floats(batch.player_mask_flat.as_slice(), device)
        .reshape([bs, MAX_PLAYERS]);
    let value_target_t = Tensor::<1>::from_floats(batch.value_target_flat.as_slice(), device)
        .reshape([bs, MAX_PLAYERS]);
    let rank_target_t = Tensor::<1>::from_floats(batch.rank_target_flat.as_slice(), device)
        .reshape([bs, MAX_PLAYERS]);
    let margin_target_t = Tensor::<1>::from_floats(batch.margin_target_flat.as_slice(), device)
        .reshape([bs, MAX_PLAYERS]);
    let turns_target_t = Tensor::<1>::from_floats(batch.turns_target_flat.as_slice(), device)
        .reshape([bs, 1]);

    let (v_log_probs, p_log_probs, aux_rank, aux_margin, aux_turns) = model.forward_batch_with_aux(
        states_t,
        actions_t,
        action_mask_t,
        player_mask_t.clone(),
    );

    let v_loss = -(value_target_t * v_log_probs).sum_dim(1).mean();
    let per_sample_p_loss = -(policy_target_t * p_log_probs).sum_dim(1);
    let p_loss = (per_sample_p_loss * policy_weight_t).sum() / batch.pw_sum.max(1.0);

    let p_denom = player_mask_t.clone().sum().clamp_min(1.0);
    let rank_diff = (aux_rank - rank_target_t) * player_mask_t.clone();
    let rank_loss = (rank_diff.clone() * rank_diff).sum() / p_denom.clone();
    let margin_diff = (aux_margin - margin_target_t) * player_mask_t;
    let margin_loss = (margin_diff.clone() * margin_diff).sum() / p_denom;
    let turns_diff = aux_turns - turns_target_t;
    let turns_loss = (turns_diff.clone() * turns_diff).mean();
    let aux_loss = rank_loss * 0.30 + margin_loss * 0.20 + turns_loss * 0.10;

    let total_loss = v_loss.clone() * 1.25 + p_loss.clone() + aux_loss.clone() * aux_scale;

    let grads = total_loss.backward();
    let grads = GradientsParams::from_grads(grads, model);
    *model = optim.step(lr, model.clone(), grads);

    (v_loss, p_loss, aux_loss)
}

/// Zeroes legacy v5/v6 weights on reclaimed v10 `FiLM` input columns (`[14, 33, 34, 36, 37]`)
/// and newly populated hijack/mover state slots (`224..=231`) so warm-starting from v9 preserves
/// 100% identical v9 behavior while starting every new v10 feature at true zero perturbation!
pub fn zero_v10_reclaimed_warmstart_columns(net: &mut FastNet) {
    const RECLAIMED_RULE_COLS: [usize; 5] = [14, 33, 34, 36, 37];
    const HIJACK_STATE_COLS: [usize; 8] = [224, 225, 226, 227, 228, 229, 230, 231];
    let zero_cols = |lin: &mut labyrinth_ai::fast_net::FastLinear, cols: &[usize]| {
        for o in 0..lin.out_dim {
            let row = o * lin.in_dim;
            for &c in cols {
                if c < lin.in_dim {
                    lin.w_t[row + c] = 0.0;
                }
            }
        }
    };
    zero_cols(&mut net.rule_fc, &RECLAIMED_RULE_COLS);
    zero_cols(&mut net.in_fc, &RECLAIMED_RULE_COLS);
    zero_cols(&mut net.in_fc, &HIJACK_STATE_COLS);
}

#[allow(clippy::too_many_arguments)]
fn train_step(
    model: &mut LabyrinthNet,
    optim: &mut ModuleOptimizer,
    replay: &VecDeque<TrainingSample>,
    batch_size: usize,
    lr: f64,
    aux_scale: f32,
    device: &Device,
    rng: &mut StdRng,
) -> (f32, f32, f32) {
    let all: Vec<usize> = (0..replay.len()).collect();
    let batch = pack_bucketed_batch(replay, &[], &all, batch_size, rng);
    let (v_loss, p_loss, aux_loss) =
        train_step_packed(model, optim, &batch, lr, aux_scale, device);
    (
        v_loss.into_scalar(),
        p_loss.into_scalar(),
        aux_loss.into_scalar(),
    )
}
