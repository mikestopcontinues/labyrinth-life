use crate::model::LabyrinthNet;
use crate::selfplay::TrainingSample;
use crate::trainer_guards::validate_losses_finite;
use burn::optim::{GradientsParams, ModuleOptimizer};
use burn::prelude::*;
use lablife_ai::encoder::{ACTION_DIM, MAX_CANDIDATE_ACTIONS, MAX_PLAYERS, STATE_DIM};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::collections::VecDeque;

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
        let u: f64 = rng.random_range(0.0f64..1.0f64);
        let p_idx =
            (((1.0 - (1.0 - u).powf(1.10)) * (n_pool as f64)).floor() as usize).min(n_pool - 1);
        let s = &replay[pool[p_idx]];
        let row = &mut state_flat[b * STATE_DIM..(b + 1) * STATE_DIM];
        row.copy_from_slice(&s.state_feat);
        if rng.random_range(0.0f64..1.0f64) < 0.20 {
            row[232..264].fill(0.0);
        }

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
pub(super) fn run_gpu_train_epoch(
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
                let batch =
                    pack_bucketed_batch(replay, small_ref, large_ref, batch_size, &mut prng);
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
                let dv = v_acc.take().map_or(0.0, |t| t.into_scalar::<f32>());
                let dp = p_acc.take().map_or(0.0, |t| t.into_scalar::<f32>());
                let da = a_acc.take().map_or(0.0, |t| t.into_scalar::<f32>());
                validate_losses_finite(step_idx + 1, dv, dp, da)
                    .unwrap_or_else(|e| panic!("GPU training aborted: {e}"));
                v_loss_sum += dv;
                p_loss_sum += dp;
                aux_loss_sum += da;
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

#[allow(clippy::too_many_arguments)]
pub(super) fn train_step(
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
