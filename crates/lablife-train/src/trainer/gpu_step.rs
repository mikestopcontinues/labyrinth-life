use crate::model::LabyrinthNet;
use crate::selfplay::TrainingSample;
use crate::trainer_guards::validate_losses_finite;
use anyhow::{Context, Result, anyhow};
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
    let pool = if use_small {
        small_indices
    } else {
        large_indices
    };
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
) -> Result<(f32, f32, f32)> {
    if steps_run == 0 || replay.is_empty() || batch_size == 0 {
        return Ok((0.0, 0.0, 0.0));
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

    let (v_sum, p_sum, a_sum) = std::thread::scope(|scope| -> Result<(f32, f32, f32)> {
        // Channel created INSIDE `thread::scope` so if `train_step_packed` ever exits early, `rx`
        // drops before `scope` joins the prefetch worker, unblocking `tx.send()` immediately.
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
            let batch = rx.recv().context("receive prefetched training batch")?;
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
                    .map_err(|e| anyhow!("GPU training aborted: {e}"))?;
                v_loss_sum += dv;
                p_loss_sum += dp;
                aux_loss_sum += da;
            }
        }
        Ok((v_loss_sum, p_loss_sum, aux_loss_sum))
    })?;

    let d = steps_run as f32;
    Ok((v_sum / d, p_sum / d, a_sum / d))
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

    let states_t =
        Tensor::<1>::from_floats(batch.state_flat.as_slice(), device).reshape([bs, STATE_DIM]);
    let actions_t = Tensor::<1>::from_floats(batch.action_flat.as_slice(), device)
        .reshape([bs, k_pad, ACTION_DIM]);
    let action_mask_t =
        Tensor::<1>::from_floats(batch.action_mask_flat.as_slice(), device).reshape([bs, k_pad]);
    let policy_target_t =
        Tensor::<1>::from_floats(batch.policy_target_flat.as_slice(), device).reshape([bs, k_pad]);
    let policy_weight_t =
        Tensor::<1>::from_floats(batch.policy_weight_flat.as_slice(), device).reshape([bs, 1]);
    let player_mask_t = Tensor::<1>::from_floats(batch.player_mask_flat.as_slice(), device)
        .reshape([bs, MAX_PLAYERS]);
    let value_target_t = Tensor::<1>::from_floats(batch.value_target_flat.as_slice(), device)
        .reshape([bs, MAX_PLAYERS]);
    let rank_target_t = Tensor::<1>::from_floats(batch.rank_target_flat.as_slice(), device)
        .reshape([bs, MAX_PLAYERS]);
    let margin_target_t = Tensor::<1>::from_floats(batch.margin_target_flat.as_slice(), device)
        .reshape([bs, MAX_PLAYERS]);
    let turns_target_t =
        Tensor::<1>::from_floats(batch.turns_target_flat.as_slice(), device).reshape([bs, 1]);

    let (v_log_probs, p_log_probs, aux_rank, aux_margin, aux_turns) =
        model.forward_batch_with_aux(states_t, actions_t, action_mask_t, player_mask_t.clone());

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
    let (v_loss, p_loss, aux_loss) = train_step_packed(model, optim, &batch, lr, aux_scale, device);
    (
        v_loss.into_scalar(),
        p_loss.into_scalar(),
        aux_loss.into_scalar(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_sample(k: usize, player_count: usize, tag: f32, policy_weight: f32) -> TrainingSample {
        let mut state_feat = [tag; STATE_DIM];
        // Distinct sentinel inside hidden-info dropout window [232..264]
        for slot in &mut state_feat[232..264] {
            *slot = 7.5 + tag;
        }
        let action_feats: Vec<[f32; ACTION_DIM]> = (0..k)
            .map(|a| [tag + (a as f32) * 0.1; ACTION_DIM])
            .collect();
        let visit_policy: Vec<f32> = (0..k)
            .map(|a| 1.0 / (k.max(1) as f32) + (a as f32) * 0.001)
            .collect();
        let mut ego_value_target = [9.0; MAX_PLAYERS];
        let mut ego_rank_target = [8.0; MAX_PLAYERS];
        let mut ego_margin_target = [7.0; MAX_PLAYERS];
        for p in 0..player_count {
            ego_value_target[p] = 0.1 * ((p + 1) as f32) + tag * 0.01;
            ego_rank_target[p] = 0.2 * ((p + 1) as f32);
            ego_margin_target[p] = -0.3 + 0.1 * (p as f32);
        }
        TrainingSample {
            state_feat,
            action_feats,
            visit_policy,
            policy_weight,
            ego_value_target,
            ego_rank_target,
            ego_margin_target,
            rem_turns_target: 12.0 + tag,
            player_count,
        }
    }

    #[test]
    fn pack_bucketed_batch_routes_k_buckets_masks_and_zeroes_padding() {
        // 0: small (k=4, 2P), 1: small boundary (k=12, 3P), 2: large (k=20, 4P), 3: oversized (k=70 > 64, 5P)
        let mut replay = VecDeque::new();
        replay.push_back(make_sample(4, 2, 1.0, 1.0));
        replay.push_back(make_sample(12, 3, 2.0, 0.0));
        replay.push_back(make_sample(20, 4, 3.0, 1.0));
        replay.push_back(make_sample(70, 5, 4.0, 0.5));

        let small_idx = [0usize, 1];
        let large_idx = [2usize, 3];
        let mut rng = StdRng::seed_from_u64(42);

        // 1. Small-only pool always uses SMALL_K_BUCKET_MAX (12) and zeroes inactive tail slots.
        let b_small = pack_bucketed_batch(&replay, &[0], &[], 8, &mut rng);
        assert_eq!(b_small.k_pad, SMALL_K_BUCKET_MAX);
        assert_eq!(b_small.batch_size, 8);
        assert!((b_small.pw_sum - 8.0).abs() < 1e-6);
        for b in 0..b_small.batch_size {
            let k = 4usize;
            for a in 0..k {
                assert_eq!(b_small.action_mask_flat[b * b_small.k_pad + a], 1.0);
                let off = (b * b_small.k_pad + a) * ACTION_DIM;
                assert_eq!(
                    &b_small.action_flat[off..off + ACTION_DIM],
                    &replay[0].action_feats[a]
                );
                assert!(
                    (b_small.policy_target_flat[b * b_small.k_pad + a] - replay[0].visit_policy[a])
                        .abs()
                        < 1e-6
                );
            }
            for a in k..b_small.k_pad {
                assert_eq!(b_small.action_mask_flat[b * b_small.k_pad + a], 0.0);
                assert_eq!(b_small.policy_target_flat[b * b_small.k_pad + a], 0.0);
                let off = (b * b_small.k_pad + a) * ACTION_DIM;
                assert!(
                    b_small.action_flat[off..off + ACTION_DIM]
                        .iter()
                        .all(|&v| v == 0.0),
                    "inactive action feature padding must be strictly zero"
                );
            }
            for p in 0..2 {
                assert_eq!(b_small.player_mask_flat[b * MAX_PLAYERS + p], 1.0);
                assert_eq!(
                    b_small.value_target_flat[b * MAX_PLAYERS + p],
                    replay[0].ego_value_target[p]
                );
                assert_eq!(
                    b_small.rank_target_flat[b * MAX_PLAYERS + p],
                    replay[0].ego_rank_target[p]
                );
                assert_eq!(
                    b_small.margin_target_flat[b * MAX_PLAYERS + p],
                    replay[0].ego_margin_target[p]
                );
            }
            for p in 2..MAX_PLAYERS {
                assert_eq!(b_small.player_mask_flat[b * MAX_PLAYERS + p], 0.0);
                assert_eq!(b_small.value_target_flat[b * MAX_PLAYERS + p], 0.0);
                assert_eq!(b_small.rank_target_flat[b * MAX_PLAYERS + p], 0.0);
                assert_eq!(b_small.margin_target_flat[b * MAX_PLAYERS + p], 0.0);
            }
            assert_eq!(b_small.turns_target_flat[b], replay[0].rem_turns_target);
        }

        // 2. Large-only pool always uses MAX_CANDIDATE_ACTIONS (64), clamps k > 64 safely, and zeroes tail.
        let b_large = pack_bucketed_batch(&replay, &[], &large_idx, 16, &mut rng);
        assert_eq!(b_large.k_pad, MAX_CANDIDATE_ACTIONS);
        let pw_expected: f32 = b_large.policy_weight_flat.iter().sum();
        assert!((b_large.pw_sum - pw_expected).abs() < 1e-6);
        for b in 0..b_large.batch_size {
            let active_k: usize = (0..b_large.k_pad)
                .filter(|&a| b_large.action_mask_flat[b * b_large.k_pad + a] > 0.5)
                .count();
            assert!(active_k == 20 || active_k == MAX_CANDIDATE_ACTIONS);
            for a in active_k..b_large.k_pad {
                assert_eq!(b_large.action_mask_flat[b * b_large.k_pad + a], 0.0);
                assert_eq!(b_large.policy_target_flat[b * b_large.k_pad + a], 0.0);
                let off = (b * b_large.k_pad + a) * ACTION_DIM;
                assert!(
                    b_large.action_flat[off..off + ACTION_DIM]
                        .iter()
                        .all(|&v| v == 0.0)
                );
            }
            let active_p: usize = (0..MAX_PLAYERS)
                .filter(|&p| b_large.player_mask_flat[b * MAX_PLAYERS + p] > 0.5)
                .count();
            assert!(active_p == 4 || active_p == 5);
            for p in active_p..MAX_PLAYERS {
                assert_eq!(b_large.value_target_flat[b * MAX_PLAYERS + p], 0.0);
                assert_eq!(b_large.rank_target_flat[b * MAX_PLAYERS + p], 0.0);
                assert_eq!(b_large.margin_target_flat[b * MAX_PLAYERS + p], 0.0);
            }
        }

        // 3. Mixed pool visits both K=12 and K=64 buckets, and applies 20% hidden-info dropout on [232..264].
        let mut saw_small = false;
        let mut saw_large = false;
        let mut saw_dropout = false;
        let mut saw_kept = false;
        for _ in 0..40 {
            let batch = pack_bucketed_batch(&replay, &small_idx, &large_idx, 4, &mut rng);
            if batch.k_pad == SMALL_K_BUCKET_MAX {
                saw_small = true;
            } else if batch.k_pad == MAX_CANDIDATE_ACTIONS {
                saw_large = true;
            } else {
                panic!("unexpected k_pad={}", batch.k_pad);
            }
            for b in 0..batch.batch_size {
                let row = &batch.state_feat_slice(b);
                if row[232..264].iter().all(|&v| v == 0.0) {
                    saw_dropout = true;
                } else {
                    saw_kept = true;
                }
                assert!(row[0] > 0.0, "non-dropout prefix must remain intact");
            }
        }
        assert!(
            saw_small && saw_large,
            "mixed pool must route to both small and large K buckets"
        );
        assert!(
            saw_dropout && saw_kept,
            "20% hidden-info dropout must both trigger and preserve"
        );
    }

    impl PackedBatch {
        fn state_feat_slice(&self, b: usize) -> &[f32] {
            &self.state_flat[b * STATE_DIM..(b + 1) * STATE_DIM]
        }
    }
}
