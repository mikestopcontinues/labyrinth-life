use crate::nn_model::SoloNet;
use crate::selfplay::SoloTrainingSample;
use anyhow::{Result, bail};
use burn::optim::{GradientsParams, ModuleOptimizer};
use burn::prelude::*;
use lablife_solo_ai::{ACTION_DIM, INPUT_DIM, MAX_CANDIDATE_ACTIONS};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::collections::VecDeque;

/// 4 K-buckets (`<= 8`, `<= 24`, `<= 40`, `<= 64`) cut wasted `O(K^2)` attention padding on GPU!
pub(super) const SMALL_K_BUCKET_MAX: usize = 8;
const K_BUCKET_CAPS: [usize; 4] = [8, 24, 40, MAX_CANDIDATE_ACTIONS];

/// Decoupled Policy (`100% has_pol`, `35%` Small-K / `65%` Large-K) + Value/Aux (`i.i.d.` all-replay)
/// GPU training batch.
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

pub(super) fn ensure_finite_losses(
    step: usize,
    p_loss: f32,
    bce_loss: f32,
    z_mse: f32,
    aux_loss: f32,
) -> Result<()> {
    if !p_loss.is_finite() || !bce_loss.is_finite() || !z_mse.is_finite() || !aux_loss.is_finite() {
        bail!(
            "non-finite GPU training loss at step {step}: p_loss={p_loss}, bce_loss={bce_loss}, z_mse={z_mse}, aux_loss={aux_loss}"
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_gpu_train_epoch(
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
) -> Result<(f32, f32, f32, f32)> {
    let limit = train_limit.min(replay.len());
    if steps_run == 0 || limit == 0 || batch_size == 0 {
        return Ok((0.0, 0.0, 0.0, 0.0));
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
    let (p_sum, bce_sum, z_sum, a_sum) =
        std::thread::scope(|scope| -> Result<(f32, f32, f32, f32)> {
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

                if (step_idx + 1) % 32 == 0 || step_idx + 1 == steps_run {
                    let p_win = p_acc.take().map_or(0.0, Tensor::into_scalar::<f32>);
                    let b_win = b_acc.take().map_or(0.0, Tensor::into_scalar::<f32>);
                    let z_win = z_acc.take().map_or(0.0, Tensor::into_scalar::<f32>);
                    let a_win = a_acc.take().map_or(0.0, Tensor::into_scalar::<f32>);
                    ensure_finite_losses(step_idx + 1, p_win, b_win, z_win, a_win)?;
                    p_loss_sum += p_win;
                    bce_loss_sum += b_win;
                    z_mse_sum += z_win;
                    aux_loss_sum += a_win;
                }
            }
            Ok((p_loss_sum, bce_loss_sum, z_mse_sum, aux_loss_sum))
        })?;

    let d = steps_run as f32;
    let avg = (p_sum / d, bce_sum / d, z_sum / d, a_sum / d);
    ensure_finite_losses(steps_run, avg.0, avg.1, avg.2, avg.3)?;
    Ok(avg)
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

    let p_loss = if batch.pol_batch_size > 0 {
        let pbs = batch.pol_batch_size;
        let k_pad = batch.k_pad;
        let pol_inputs_t = Tensor::<1>::from_floats(batch.pol_input_flat.as_slice(), device)
            .reshape([pbs, INPUT_DIM]);
        let actions_t = Tensor::<1>::from_floats(batch.action_flat.as_slice(), device)
            .reshape([pbs, k_pad, ACTION_DIM]);
        let action_mask_t = Tensor::<1>::from_floats(batch.action_mask_flat.as_slice(), device)
            .reshape([pbs, k_pad]);
        let policy_target_t = Tensor::<1>::from_floats(batch.policy_target_flat.as_slice(), device)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn synthetic_sample(
        id: usize,
        k: usize,
        policy_weight: f32,
        z_target: f32,
        win_target: f32,
        root_pwin: f32,
        prog_target: f32,
        rem_turns_target: f32,
    ) -> SoloTrainingSample {
        let mut input_feat = [0.0f32; INPUT_DIM];
        input_feat[0] = id as f32;
        input_feat[INPUT_DIM - 1] = (id as f32) * 0.25 + 1.0;

        let mut action_feats = Vec::with_capacity(k);
        let mut policy_target = Vec::with_capacity(k);
        for a in 0..k {
            let mut af = [0.0f32; ACTION_DIM];
            af[0] = (id * 100 + a) as f32;
            af[ACTION_DIM - 1] = (a + 1) as f32;
            action_feats.push(af);
            policy_target.push(if k > 0 { 1.0 / k as f32 } else { 0.0 });
        }

        SoloTrainingSample {
            input_feat,
            action_feats,
            policy_target,
            policy_weight,
            z_target,
            win_target,
            root_pwin,
            prog_target,
            rem_turns_target,
            archetype_idx: (id % 4) as u8,
        }
    }

    #[test]
    fn ensure_finite_losses_accepts_finite_and_rejects_nan_or_inf() {
        assert!(ensure_finite_losses(32, 1.2, 0.5, 0.25, 0.1).is_ok());
        assert!(ensure_finite_losses(32, f32::NAN, 0.5, 0.25, 0.1).is_err());
        assert!(ensure_finite_losses(32, 1.2, f32::INFINITY, 0.25, 0.1).is_err());
        assert!(ensure_finite_losses(32, 1.2, 0.5, f32::NEG_INFINITY, 0.1).is_err());
        assert!(ensure_finite_losses(32, 1.2, 0.5, 0.25, f32::NAN).is_err());
    }

    #[test]
    fn pack_decoupled_solo_batch_enforces_k_buckets_masks_and_zero_padding() {
        assert_eq!(bucket_for_k(1), 0);
        assert_eq!(bucket_for_k(8), 0);
        assert_eq!(bucket_for_k(9), 1);
        assert_eq!(bucket_for_k(24), 1);
        assert_eq!(bucket_for_k(25), 2);
        assert_eq!(bucket_for_k(40), 2);
        assert_eq!(bucket_for_k(41), 3);
        assert_eq!(bucket_for_k(64), 3);

        // Exercise every K-bucket cap (`8`, `24`, `40`, `64`) including partial fill and >64 clamp.
        let cases: [(usize, usize, usize); 5] = [
            (0, 5, 8),
            (1, 13, 24),
            (2, 29, 40),
            (3, 47, 64),
            (3, 70, 64),
        ];
        for (bucket_idx, raw_k, expected_k_pad) in cases {
            let mut replay = VecDeque::new();
            replay.push_back(synthetic_sample(7, raw_k, 1.0, 0.4, 1.0, 0.7, 0.8, 0.3));
            let mut pol_buckets: [Vec<usize>; 4] = Default::default();
            pol_buckets[bucket_idx].push(0);

            let mut rng = StdRng::seed_from_u64(1234 + raw_k as u64);
            let batch =
                pack_decoupled_solo_batch(&replay, 1, None, &pol_buckets, None, 4, &mut rng);

            assert_eq!(batch.k_pad, expected_k_pad);
            assert_eq!(batch.pol_batch_size, 4);
            assert_eq!(batch.val_batch_size, 1);
            assert_eq!(batch.pol_input_flat.len(), 4 * INPUT_DIM);
            assert_eq!(batch.action_flat.len(), 4 * expected_k_pad * ACTION_DIM);
            assert_eq!(batch.action_mask_flat.len(), 4 * expected_k_pad);
            assert_eq!(batch.policy_target_flat.len(), 4 * expected_k_pad);

            let active_k = raw_k.min(expected_k_pad);
            for b in 0..4 {
                assert_eq!(
                    batch.pol_input_flat[b * INPUT_DIM].to_bits(),
                    7.0f32.to_bits()
                );
                for a in 0..expected_k_pad {
                    let mask = batch.action_mask_flat[b * expected_k_pad + a];
                    let target = batch.policy_target_flat[b * expected_k_pad + a];
                    let off = (b * expected_k_pad + a) * ACTION_DIM;
                    let af = &batch.action_flat[off..off + ACTION_DIM];
                    if a < active_k {
                        assert_eq!(
                            mask.to_bits(),
                            1.0f32.to_bits(),
                            "active slot {a} must have mask 1.0"
                        );
                        assert!((target - 1.0 / raw_k as f32).abs() < 1e-6);
                        assert_eq!(af[0].to_bits(), ((700 + a) as f32).to_bits());
                        assert_eq!(af[ACTION_DIM - 1].to_bits(), ((a + 1) as f32).to_bits());
                    } else {
                        assert_eq!(
                            mask.to_bits(),
                            0.0f32.to_bits(),
                            "padded slot {a} must have mask 0.0"
                        );
                        assert_eq!(
                            target.to_bits(),
                            0.0f32.to_bits(),
                            "padded slot {a} must have target 0.0"
                        );
                        assert!(
                            af.iter().all(|&v| v.to_bits() == 0.0f32.to_bits()),
                            "padded action_flat slot {a} must be all zeros"
                        );
                    }
                }
            }
        }

        // Empty policy pools produce a valid value-only batch with empty policy tensors.
        let mut replay = VecDeque::new();
        replay.push_back(synthetic_sample(1, 0, 0.0, -0.5, 0.0, 0.2, 0.3, 0.9));
        let empty_buckets: [Vec<usize>; 4] = Default::default();
        let mut rng = StdRng::seed_from_u64(99);
        let batch = pack_decoupled_solo_batch(&replay, 1, None, &empty_buckets, None, 8, &mut rng);
        assert_eq!(batch.pol_batch_size, 0);
        assert_eq!(batch.pol_input_flat.len(), 0);
        assert_eq!(batch.action_flat.len(), 0);
        assert_eq!(batch.action_mask_flat.len(), 0);
        assert_eq!(batch.policy_target_flat.len(), 0);
        assert_eq!(batch.val_batch_size, 1);
    }

    #[test]
    fn pack_decoupled_solo_batch_soft_win_clamping_and_recency_weighting() {
        // 1. Exact soft-win formula & clamping for policy_weight=0 vs 1 and out-of-range root_pwin.
        let win_cases = [
            // (policy_weight, win_target, root_pwin, expected_soft_win)
            (0.0f32, 0.0f32, 0.95f32, 0.02f32),
            (0.0, 1.0, 0.01, 0.98),
            (1.0, 0.0, -3.5, 0.75 * 0.02 + 0.25 * 0.02),
            (1.0, 0.0, 4.2, 0.75 * 0.02 + 0.25 * 0.98),
            (1.0, 1.0, -1.0, 0.75 * 0.98 + 0.25 * 0.02),
            (1.0, 1.0, 0.60, 0.75 * 0.98 + 0.25 * 0.60),
        ];
        for (i, &(pw, wt, rp, exp_sw)) in win_cases.iter().enumerate() {
            let mut replay = VecDeque::new();
            replay.push_back(synthetic_sample(i, 3, pw, -0.25, wt, rp, 0.71, 0.44));
            let empty_buckets: [Vec<usize>; 4] = Default::default();
            let mut rng = StdRng::seed_from_u64(700 + i as u64);
            let batch =
                pack_decoupled_solo_batch(&replay, 1, None, &empty_buckets, None, 1, &mut rng);
            assert_eq!(batch.val_scalars_flat[0].to_bits(), (-0.25f32).to_bits());
            assert!(
                (batch.val_scalars_flat[1] - exp_sw).abs() < 1e-6,
                "case {i}: got {}, expected {exp_sw}",
                batch.val_scalars_flat[1]
            );
            assert_eq!(batch.val_scalars_flat[2].to_bits(), 0.71f32.to_bits());
            assert_eq!(batch.val_scalars_flat[3].to_bits(), 0.44f32.to_bits());
        }

        // 2. Recency weighting strongly oversamples `[recent_start..train_limit)` for both policy & value.
        let total = 200usize;
        let recent_start = 150usize; // top 25% of replay (`rec_len = 50 >= 32`)
        let mut replay = VecDeque::with_capacity(total);
        let mut pol_buckets: [Vec<usize>; 4] = Default::default();
        let mut recent_pol_buckets: [Vec<usize>; 4] = Default::default();
        for i in 0..total {
            replay.push_back(synthetic_sample(i, 4, 1.0, 0.0, 1.0, 0.5, 0.5, 0.5));
            pol_buckets[0].push(i);
            if i >= recent_start {
                recent_pol_buckets[0].push(i);
            }
        }

        let mut rng_unif = StdRng::seed_from_u64(4242);
        let batch_unif =
            pack_decoupled_solo_batch(&replay, total, None, &pol_buckets, None, 200, &mut rng_unif);
        let unif_pol_recent = (0..batch_unif.pol_batch_size)
            .filter(|&b| batch_unif.pol_input_flat[b * INPUT_DIM] >= recent_start as f32)
            .count();
        let unif_val_recent = (0..batch_unif.val_batch_size)
            .filter(|&b| batch_unif.val_input_flat[b * INPUT_DIM] >= recent_start as f32)
            .count();

        let mut rng_rec = StdRng::seed_from_u64(4242);
        let batch_rec = pack_decoupled_solo_batch(
            &replay,
            total,
            Some(recent_start),
            &pol_buckets,
            Some(&recent_pol_buckets),
            200,
            &mut rng_rec,
        );
        let rec_pol_recent = (0..batch_rec.pol_batch_size)
            .filter(|&b| batch_rec.pol_input_flat[b * INPUT_DIM] >= recent_start as f32)
            .count();
        let rec_val_recent = (0..batch_rec.val_batch_size)
            .filter(|&b| batch_rec.val_input_flat[b * INPUT_DIM] >= recent_start as f32)
            .count();

        // Uniform top-25% is ~50/200; recency-weighted (40% direct + power-law 1.65) is ~125+/200.
        assert!(
            unif_pol_recent < 75 && rec_pol_recent > 105,
            "expected strong policy recency uplift: uniform={unif_pol_recent}/200 vs recent={rec_pol_recent}/200"
        );
        assert!(
            unif_val_recent < 75 && rec_val_recent > 100,
            "expected strong value recency uplift: uniform={unif_val_recent}/200 vs recent={rec_val_recent}/200"
        );
    }
}
