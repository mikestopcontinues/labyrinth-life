use labyrinth_ai::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, STATE_DIM};
use crate::model::{FastNet, LabyrinthNet, LabyrinthNetConfig};
use crate::selfplay::{
    SelfPlayConfig, TrainingSample, run_expert_warmstart_batch, run_self_play_batch,
};
use burn::grad_clipping::GradientClippingConfig;
use burn::module::Module;
use burn::optim::{AdamWConfig, GradientsParams, ModuleOptimizer};
use burn::prelude::*;
use rand::Rng;
use rand::SeedableRng;
use rand::rngs::StdRng;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct TrainConfig {
    pub iterations: usize,
    pub games_per_iter: usize,
    pub mcts_sims: usize,
    pub batch_size: usize,
    pub train_steps_per_iter: usize,
    pub replay_capacity: usize,
    pub learning_rate: f64,
    pub weight_decay: f32,
    pub checkpoint_dir: PathBuf,
    pub checkpoint_every: usize,
    pub warmstart_games: usize,
    pub warmstart_steps: usize,
}

impl Default for TrainConfig {
    fn default() -> Self {
        Self {
            iterations: 30,
            games_per_iter: 48,
            mcts_sims: 32,
            batch_size: 256,
            train_steps_per_iter: 80,
            replay_capacity: 120_000,
            learning_rate: 1.5e-3,
            weight_decay: 1e-4,
            checkpoint_dir: PathBuf::from("checkpoints/generalist-v1"),
            checkpoint_every: 5,
            warmstart_games: 0,
            warmstart_steps: 400,
        }
    }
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
    let device = Device::default();
    let cfg = LabyrinthNetConfig::new();
    let model = LabyrinthNet::new(&cfg, &device).load_file(path);
    model.to_fast_net()
}

pub fn run_training(cfg: &TrainConfig) {
    std::fs::create_dir_all(&cfg.checkpoint_dir).expect("create checkpoint dir");

    // Native Apple Silicon Metal GPU with dynamic Autodiff!
    let device = Device::default().autodiff();
    let net_cfg = LabyrinthNetConfig::new();
    let mut model = LabyrinthNet::new(&net_cfg, &device);
    let mut optim = AdamWConfig::new()
        .with_weight_decay(cfg.weight_decay)
        .with_grad_clipping(Some(GradientClippingConfig::Norm(1.0)))
        .init();

    // Save initial iter-000 checkpoint so we can track learning curve from scratch!
    save_checkpoint(&model, &cfg.checkpoint_dir.join("iter-000.bpk"));

    let mut replay: VecDeque<TrainingSample> = VecDeque::with_capacity(cfg.replay_capacity);
    let mut rng = StdRng::seed_from_u64(42);
    let sp_cfg = SelfPlayConfig {
        games_per_iter: cfg.games_per_iter,
        mcts_sims: cfg.mcts_sims,
        ..SelfPlayConfig::default()
    };

    println!(
        "=== Burn 0.22.1 Metal/WGPU Generalist AlphaZero Trainer ===\n\
         Device: {:?}\n\
         Iterations: {} | Games/iter: {} | MCTS sims: {} | Batch: {} | Steps/iter: {}\n\
         Checkpoints: {}",
        device,
        cfg.iterations,
        cfg.games_per_iter,
        cfg.mcts_sims,
        cfg.batch_size,
        cfg.train_steps_per_iter,
        cfg.checkpoint_dir.display()
    );

    let total_t0 = Instant::now();

    // Optional AlphaGo Supervised Warm-Start phase (gives MCTS a sharp tactical prior before RL!)
    if cfg.warmstart_games > 0 {
        let ws_t0 = Instant::now();
        let ws = run_expert_warmstart_batch(cfg.warmstart_games, sp_cfg.canonical_prob);
        let ws_gen_sec = ws_t0.elapsed().as_secs_f32();
        let ws_n = ws.samples.len();
        for s in ws.samples {
            if replay.len() >= cfg.replay_capacity {
                replay.pop_front();
            }
            replay.push_back(s);
        }
        let tr_t0 = Instant::now();
        let mut vl_sum = 0.0f32;
        let mut pl_sum = 0.0f32;
        for step in 0..cfg.warmstart_steps {
            let lr = cfg.learning_rate * (0.2 + 0.8 * (1.0 - (step as f64) / (cfg.warmstart_steps.max(1) as f64)));
            let (vl, pl) = train_step(
                &mut model,
                &mut optim,
                &replay,
                cfg.batch_size.min(replay.len()),
                lr,
                &device,
                &mut rng,
            );
            vl_sum += vl;
            pl_sum += pl;
        }
        save_checkpoint(&model, &cfg.checkpoint_dir.join("sl-warmstart.bpk"));
        println!(
            "SL Warm-Start | Gen {:.1}s ({}g, {} done, {} smp, avg {:.1}t) | GPU {:.1}s ({} steps, v_loss {:.4}, p_loss {:.4}) [SAVED sl-warmstart.bpk]",
            ws_gen_sec,
            ws.games,
            ws.completed,
            ws_n,
            ws.avg_turns,
            tr_t0.elapsed().as_secs_f32(),
            cfg.warmstart_steps,
            vl_sum / (cfg.warmstart_steps.max(1) as f32),
            pl_sum / (cfg.warmstart_steps.max(1) as f32),
        );
        // Keep 25% of warm-start replay as anchor while RL self-play replaces the buffer
        let keep = replay.len() / 4;
        while replay.len() > keep {
            replay.pop_front();
        }
    }

    for iter in 1..=cfg.iterations {
        let sp_t0 = Instant::now();
        let fast_net = model.to_fast_net();
        let sp = run_self_play_batch(&fast_net, iter, &sp_cfg);
        let sp_sec = sp_t0.elapsed().as_secs_f32();
        let new_samples = sp.samples.len();

        for sample in sp.samples {
            if replay.len() >= cfg.replay_capacity {
                replay.pop_front();
            }
            replay.push_back(sample);
        }

        let progress = (iter as f64) / (cfg.iterations.max(1) as f64);
        let lr = cfg.learning_rate
            * (0.15 + 0.85 * 0.5 * (1.0 + (std::f64::consts::PI * progress).cos()));

        let tr_t0 = Instant::now();
        let mut v_loss_sum = 0.0f32;
        let mut p_loss_sum = 0.0f32;
        let steps_run = if replay.len() >= cfg.batch_size {
            cfg.train_steps_per_iter
        } else {
            (cfg.train_steps_per_iter / 2).max(4)
        };

        for _ in 0..steps_run {
            let (vl, pl) = train_step(
                &mut model,
                &mut optim,
                &replay,
                cfg.batch_size.min(replay.len()),
                lr,
                &device,
                &mut rng,
            );
            v_loss_sum += vl;
            p_loss_sum += pl;
        }
        let tr_sec = tr_t0.elapsed().as_secs_f32();

        let avg_vl = v_loss_sum / (steps_run as f32);
        let avg_pl = p_loss_sum / (steps_run as f32);
        let elapsed_total = total_t0.elapsed().as_secs_f32();

        let saved_tag = if iter % cfg.checkpoint_every == 0 || iter == cfg.iterations {
            let p = cfg.checkpoint_dir.join(format!("iter-{iter:03}.bpk"));
            save_checkpoint(&model, &p);
            " [SAVED]"
        } else {
            ""
        };

        println!(
            "Iter {:>3}/{} | SP {:>4.1}s ({}g, {} done, {:>5} smp, avg {:.1}t, SD {:>2.0}%) | \
             GPU {:>4.1}s (v_loss {:.4}, p_loss {:.4}, lr {:.1e}) | buf {:>5} | tot {:>5.0}s{}",
            iter,
            cfg.iterations,
            sp_sec,
            sp.games,
            sp.completed,
            new_samples,
            sp.avg_turns,
            sp.sd_rate * 100.0,
            tr_sec,
            avg_vl,
            avg_pl,
            lr,
            replay.len(),
            elapsed_total,
            saved_tag,
        );
    }
}

fn train_step(
    model: &mut LabyrinthNet,
    optim: &mut ModuleOptimizer,
    replay: &VecDeque<TrainingSample>,
    batch_size: usize,
    lr: f64,
    device: &Device,
    rng: &mut StdRng,
) -> (f32, f32) {
    let n_buf = replay.len();
    let mut state_flat = vec![0.0f32; batch_size * STATE_DIM];
    let mut action_flat = vec![0.0f32; batch_size * MAX_CANDIDATE_ACTIONS * ACTION_DIM];
    let mut action_mask_flat = vec![0.0f32; batch_size * MAX_CANDIDATE_ACTIONS];
    let mut policy_target_flat = vec![0.0f32; batch_size * MAX_CANDIDATE_ACTIONS];
    let mut player_mask_flat = vec![0.0f32; batch_size * MAX_PLAYERS];
    let mut value_target_flat = vec![0.0f32; batch_size * MAX_PLAYERS];

    for b in 0..batch_size {
        let s = &replay[rng.random_range(0..n_buf)];
        state_flat[b * STATE_DIM..(b + 1) * STATE_DIM].copy_from_slice(&s.state_feat);

        let k = s.action_feats.len().min(MAX_CANDIDATE_ACTIONS);
        for i in 0..k {
            let a_off = (b * MAX_CANDIDATE_ACTIONS + i) * ACTION_DIM;
            action_flat[a_off..a_off + ACTION_DIM].copy_from_slice(&s.action_feats[i]);
            action_mask_flat[b * MAX_CANDIDATE_ACTIONS + i] = 1.0;
            policy_target_flat[b * MAX_CANDIDATE_ACTIONS + i] = s.visit_policy[i];
        }
        for p in 0..s.player_count {
            player_mask_flat[b * MAX_PLAYERS + p] = 1.0;
            value_target_flat[b * MAX_PLAYERS + p] = s.ego_value_target[p];
        }
    }

    let states =
        Tensor::<1>::from_floats(state_flat.as_slice(), device).reshape([batch_size, STATE_DIM]);
    let actions = Tensor::<1>::from_floats(action_flat.as_slice(), device).reshape([
        batch_size,
        MAX_CANDIDATE_ACTIONS,
        ACTION_DIM,
    ]);
    let action_mask = Tensor::<1>::from_floats(action_mask_flat.as_slice(), device)
        .reshape([batch_size, MAX_CANDIDATE_ACTIONS]);
    let policy_target = Tensor::<1>::from_floats(policy_target_flat.as_slice(), device)
        .reshape([batch_size, MAX_CANDIDATE_ACTIONS]);
    let player_mask = Tensor::<1>::from_floats(player_mask_flat.as_slice(), device)
        .reshape([batch_size, MAX_PLAYERS]);
    let value_target = Tensor::<1>::from_floats(value_target_flat.as_slice(), device)
        .reshape([batch_size, MAX_PLAYERS]);

    let (v_log_probs, p_log_probs) =
        model.forward_batch(states, actions, action_mask, player_mask);

    let v_loss = (value_target * v_log_probs).sum_dim(1).mean().neg();
    let p_loss = (policy_target * p_log_probs).sum_dim(1).mean().neg();
    let total_loss = v_loss.clone() + p_loss.clone();

    let vl: f32 = v_loss.into_scalar::<f32>();
    let pl: f32 = p_loss.into_scalar::<f32>();

    let grads = total_loss.backward();
    let grads = GradientsParams::from_grads(grads, model);
    *model = optim.step(lr, model.clone(), grads);

    (vl, pl)
}
