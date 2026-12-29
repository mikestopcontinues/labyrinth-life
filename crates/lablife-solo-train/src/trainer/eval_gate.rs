use super::gpu_step::SMALL_K_BUCKET_MAX;
use crate::selfplay::{
    SOLO_V7_ARCHETYPE_COUNT, SOLO_V7_ARCHETYPE_NAMES, SoloTrainingSample, solo_v7_eval_configs,
};
use anyhow::Result;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::default_canonical_deck;
use lablife_solo_ai::{
    ACTION_DIM, INPUT_DIM, MAX_SOLO_TRUNK_BATCH, SoloFastBatchWorkspace, SoloFastNet,
    SoloFastWorkspace, SoloGumbelConfig, play_solo_games_with_net_batched,
};
use rayon::prelude::*;
use std::collections::VecDeque;

pub(super) struct HeldoutGateStats {
    pub small_n: u32,
    pub small_top1: f32,
    pub small_ce: f32,
    pub large_n: u32,
    pub large_top1: f32,
    pub large_top3: f32,
    pub large_ce: f32,
    pub large_kl: f32,
    pub val_n: u32,
    pub brier: f32,
    pub z_mse: f32,
    pub mean_pwin: f32,
    pub mean_win: f32,
    pub brier_by_arch: [f32; SOLO_V7_ARCHETYPE_COUNT],
}

pub(super) fn evaluate_heldout_gate(
    net: &SoloFastNet,
    replay: &VecDeque<SoloTrainingSample>,
    val_start: usize,
) -> HeldoutGateStats {
    let val_samples: Vec<&SoloTrainingSample> = replay.iter().skip(val_start).collect();
    let per_item: Vec<_> = val_samples
        .par_chunks(MAX_SOLO_TRUNK_BATCH)
        .map_init(
            || {
                (
                    SoloFastBatchWorkspace::new(),
                    SoloFastWorkspace::new(),
                    Vec::<[f32; INPUT_DIM]>::with_capacity(MAX_SOLO_TRUNK_BATCH),
                    Vec::with_capacity(MAX_SOLO_TRUNK_BATCH),
                )
            },
            |(bws, ws, in_buf, ev_buf), chunk| {
                in_buf.clear();
                let mut act_slices: Vec<&[[f32; ACTION_DIM]]> = Vec::with_capacity(chunk.len());
                for s in chunk {
                    in_buf.push(s.input_feat);
                    act_slices.push(s.action_feats.as_slice());
                }
                net.evaluate_batch_with_ws(in_buf, &act_slices, bws, ws, ev_buf);
                let mut out = Vec::with_capacity(chunk.len());
                for (s, ev) in chunk.iter().zip(ev_buf.iter()) {
                    let k = s.action_feats.len();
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
                    out.push((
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
                    ));
                }
                out
            },
        )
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

type ArchEvalWorkChunk = (usize, usize, bool, Vec<(String, u64)>);

pub(super) fn evaluate_four_archetypes(
    net: &SoloFastNet,
    eval_sims: usize,
    games_per_arch: u32,
) -> Result<(
    [f32; SOLO_V7_ARCHETYPE_COUNT],
    [f32; SOLO_V7_ARCHETYPE_COUNT],
)> {
    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    let eval_cfgs = solo_v7_eval_configs();
    let total_games = eval_cfgs.len() * 2 * (games_per_arch as usize);
    let chunk_sz = total_games
        .div_ceil(rayon::current_num_threads().max(1))
        .clamp(1, MAX_SOLO_TRUNK_BATCH);
    let mut work: Vec<ArchEvalWorkChunk> = Vec::new();
    for (pos, &(arch_idx, _)) in eval_cfgs.iter().enumerate() {
        let ai = arch_idx as usize;
        for is_az in [false, true] {
            let jobs: Vec<(String, u64)> = (0..games_per_arch)
                .map(|i| {
                    if is_az {
                        (
                            format!("solo-eval-az:{ai}:{i}"),
                            0x4001_u64.wrapping_add(u64::from(i) * 97 + ai as u64 * 17),
                        )
                    } else {
                        (
                            format!("solo-eval-pol:{ai}:{i}"),
                            0x2001_u64.wrapping_add(u64::from(i) * 97 + ai as u64 * 17),
                        )
                    }
                })
                .collect();
            for chunk in jobs.chunks(chunk_sz) {
                work.push((pos, ai, is_az, chunk.to_vec()));
            }
        }
    }
    let outcomes: Vec<(usize, bool, u32)> = work
        .into_par_iter()
        .map(|(pos, ai, is_az, jobs)| {
            let cfg = &eval_cfgs[pos].1;
            let search_cfg = if is_az {
                SoloGumbelConfig::eval_az(eval_sims)
            } else {
                SoloGumbelConfig::policy_only()
            };
            let wins = play_solo_games_with_net_batched(&jobs, cfg, &cards, net, search_cfg)
                .map_or(0u32, |rs| rs.iter().filter(|r| r.won).count() as u32);
            (ai, is_az, wins)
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

pub(super) fn compute_oos_brier_by_arch(
    net: &SoloFastNet,
    samples: &[SoloTrainingSample],
) -> [f32; SOLO_V7_ARCHETYPE_COUNT] {
    let stride = (samples.len() / 384).max(1);
    let probes: Vec<&SoloTrainingSample> = samples.iter().step_by(stride).take(384).collect();
    let pairs: Vec<(usize, f32)> = probes
        .par_chunks(MAX_SOLO_TRUNK_BATCH)
        .map_init(
            || {
                (
                    SoloFastBatchWorkspace::new(),
                    SoloFastWorkspace::new(),
                    Vec::<[f32; INPUT_DIM]>::with_capacity(MAX_SOLO_TRUNK_BATCH),
                    Vec::with_capacity(MAX_SOLO_TRUNK_BATCH),
                )
            },
            |(bws, ws, in_buf, ev_buf), chunk| {
                in_buf.clear();
                // Value-only Brier probe: pass empty action slices so `state_to_act` + policy head are skipped!
                let empty_acts: [&[[f32; ACTION_DIM]]; MAX_SOLO_TRUNK_BATCH] =
                    [&[]; MAX_SOLO_TRUNK_BATCH];
                for s in chunk {
                    in_buf.push(s.input_feat);
                }
                net.evaluate_batch_with_ws(in_buf, &empty_acts[..chunk.len()], bws, ws, ev_buf);
                chunk
                    .iter()
                    .zip(ev_buf.iter())
                    .map(|(s, ev)| {
                        let err = ev.val_pwin - s.win_target;
                        (
                            (s.archetype_idx as usize).min(SOLO_V7_ARCHETYPE_COUNT - 1),
                            err * err,
                        )
                    })
                    .collect::<Vec<_>>()
            },
        )
        .flatten()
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

pub(super) fn print_arch_line(prefix: &str, vals: &[f32; SOLO_V7_ARCHETYPE_COUNT]) {
    print!("{prefix}:");
    for (i, name) in SOLO_V7_ARCHETYPE_NAMES.iter().enumerate() {
        print!(" {name}={:.2}", vals[i]);
    }
    println!();
}

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_solo_ai::{
        ACTION_DIM, INPUT_DIM, RULE_DIM, SOLO_ACTION_HIDDEN_DIM, SOLO_HIDDEN_DIM,
        SOLO_NUM_RES_BLOCKS, SOLO_RULE_HIDDEN_DIM, SoloFastLayerNorm, SoloFastLinear,
        SoloFastResBlock,
    };

    /// Constructs a pure-CPU analytical `SoloFastNet` whose outputs are exact closed-form:
    /// - `val_z = z_raw.tanh()`
    /// - `val_pwin = 1 / (1 + exp(-pwin_logit))`
    /// - `logits[a] = action_feats[a][0]` (via `act_skip.w_t[0] = 1.0`, zeroed hidden layers)
    fn analytical_solo_fast_net(z_raw: f32, pwin_logit: f32) -> SoloFastNet {
        let mut res_blocks = Vec::with_capacity(SOLO_NUM_RES_BLOCKS);
        for _ in 0..SOLO_NUM_RES_BLOCKS {
            res_blocks.push(SoloFastResBlock {
                ln1: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
                fc1: SoloFastLinear::zeros(SOLO_HIDDEN_DIM, SOLO_HIDDEN_DIM),
                ln2: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
                film_fc: SoloFastLinear::zeros(SOLO_RULE_HIDDEN_DIM, SOLO_HIDDEN_DIM * 2),
                fc2: SoloFastLinear::zeros(SOLO_HIDDEN_DIM, SOLO_HIDDEN_DIM),
            });
        }
        let mut val_fc2 = SoloFastLinear::zeros(SOLO_ACTION_HIDDEN_DIM, 2);
        val_fc2.b = vec![z_raw, pwin_logit];
        let mut act_skip = SoloFastLinear::zeros(ACTION_DIM, 1);
        act_skip.w_t[0] = 1.0;

        SoloFastNet {
            rule_fc1: SoloFastLinear::zeros(RULE_DIM, SOLO_RULE_HIDDEN_DIM),
            rule_fc2: SoloFastLinear::zeros(SOLO_RULE_HIDDEN_DIM, SOLO_RULE_HIDDEN_DIM),
            in_fc: SoloFastLinear::zeros(INPUT_DIM, SOLO_HIDDEN_DIM),
            in_ln: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
            res_blocks,
            trunk_ln: SoloFastLayerNorm::identity(SOLO_HIDDEN_DIM),
            val_fc1: SoloFastLinear::zeros(SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM),
            val_fc2,
            state_to_act: SoloFastLinear::zeros(SOLO_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM),
            act_fc1: SoloFastLinear::zeros(ACTION_DIM, SOLO_ACTION_HIDDEN_DIM),
            act_ln1: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            act_film_fc: SoloFastLinear::zeros(SOLO_RULE_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM * 2),
            attn_ln: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            attn_qkv: SoloFastLinear::zeros(SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM * 3),
            attn_out: SoloFastLinear::zeros(SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM),
            act_ffn_ln: SoloFastLayerNorm::identity(SOLO_ACTION_HIDDEN_DIM),
            act_ffn1: SoloFastLinear::zeros(SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM),
            act_ffn2: SoloFastLinear::zeros(SOLO_ACTION_HIDDEN_DIM, SOLO_ACTION_HIDDEN_DIM),
            act_score: SoloFastLinear::zeros(SOLO_ACTION_HIDDEN_DIM, 64),
            act_out: SoloFastLinear::zeros(64, 1),
            act_skip,
        }
    }

    fn make_gate_sample(
        logits: &[f32],
        policy_target: Vec<f32>,
        policy_weight: f32,
        z_target: f32,
        win_target: f32,
        archetype_idx: u8,
    ) -> SoloTrainingSample {
        let mut action_feats = Vec::with_capacity(logits.len());
        for &l in logits {
            let mut af = [0.0f32; ACTION_DIM];
            af[0] = l;
            action_feats.push(af);
        }
        SoloTrainingSample {
            input_feat: [0.0f32; INPUT_DIM],
            action_feats,
            policy_target,
            policy_weight,
            z_target,
            win_target,
            root_pwin: 0.5,
            prog_target: 0.5,
            rem_turns_target: 0.5,
            archetype_idx,
        }
    }

    fn softmax_f64(logits: &[f32]) -> Vec<f64> {
        let max_l = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max) as f64;
        let exps: Vec<f64> = logits
            .iter()
            .map(|&l| (f64::from(l) - max_l).exp())
            .collect();
        let sum: f64 = exps.iter().sum();
        exps.into_iter().map(|e| e / sum).collect()
    }

    fn ce_and_kl_f64(target: &[f32], logits: &[f32]) -> (f64, f64) {
        let priors = softmax_f64(logits);
        let ce: f64 = target
            .iter()
            .zip(&priors)
            .map(|(&t, &p)| -f64::from(t) * p.max(1e-8).ln())
            .sum();
        let ent: f64 = target
            .iter()
            .filter(|&&t| t > 1e-8)
            .map(|&t| -f64::from(t) * f64::from(t).ln())
            .sum();
        (ce, (ce - ent).max(0.0))
    }

    #[test]
    fn evaluate_heldout_gate_matches_exact_brier_ce_topk_and_kl_math() {
        let z_raw = 0.5f32;
        let pwin_logit = 0.0f32; // sigmoid(0.0) == 0.5 exactly
        let net = analytical_solo_fast_net(z_raw, pwin_logit);
        let pred_z = z_raw.tanh();
        let pred_pwin = 0.5f32;

        let mut replay = VecDeque::new();
        // Prefix sample before `val_start = 1`: must be completely ignored!
        replay.push_back(make_gate_sample(
            &[10.0, 0.0],
            vec![0.0, 1.0],
            1.0,
            -99.0,
            99.0,
            0,
        ));

        // 1. Small-K (k=4 <= 8): Top-1 HIT (target arg=1, pred arg=1), soft target!
        let sm1_logits = [0.0f32, 2.0, -1.0, 0.5];
        let sm1_tgt = vec![0.1, 0.7, 0.1, 0.1];
        replay.push_back(make_gate_sample(
            &sm1_logits,
            sm1_tgt.clone(),
            1.0,
            0.2,
            1.0,
            0,
        ));

        // 2. Small-K (k=3 <= 8): Top-1 MISS (target arg=2, pred arg=0)
        let sm2_logits = [1.5f32, 0.5, -0.5];
        let sm2_tgt = vec![0.1, 0.2, 0.7];
        replay.push_back(make_gate_sample(
            &sm2_logits,
            sm2_tgt.clone(),
            1.0,
            -0.4,
            0.0,
            1,
        ));

        // 3. Large-K (k=10 > 8): Top-1 HIT (and Top-3 HIT), target arg=0, soft target
        let lg1_logits = [3.0f32, 1.0, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0, -2.5, -3.0];
        let lg1_tgt = vec![0.6, 0.2, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        replay.push_back(make_gate_sample(
            &lg1_logits,
            lg1_tgt.clone(),
            1.0,
            0.8,
            1.0,
            2,
        ));

        // 4. Large-K (k=10 > 8): Top-1 MISS, Top-3 HIT (target arg=2 is 3rd highest logit)
        let lg2_logits = [2.5f32, 2.0, 1.5, 0.0, -0.2, -0.4, -0.6, -0.8, -1.0, -1.2];
        let lg2_tgt = vec![0.1, 0.1, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        replay.push_back(make_gate_sample(
            &lg2_logits,
            lg2_tgt.clone(),
            1.0,
            0.0,
            0.0,
            2,
        ));

        // 5. Large-K (k=10 > 8): Top-1 MISS & Top-3 MISS (target arg=9 is lowest logit)
        let lg3_logits = [2.0f32, 1.8, 1.6, 1.4, 1.2, 1.0, 0.8, 0.6, 0.4, -2.0];
        let lg3_tgt = vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.9];
        replay.push_back(make_gate_sample(
            &lg3_logits,
            lg3_tgt.clone(),
            1.0,
            -0.6,
            1.0,
            3,
        ));

        // 6. Value-only sample (`policy_weight = 0.0`, `k = 0`): excluded from policy, included in val/arch!
        replay.push_back(make_gate_sample(&[], vec![], 0.0, 0.4, 0.0, 3));

        let stats = evaluate_heldout_gate(&net, &replay, 1);

        let (sm1_ce, _) = ce_and_kl_f64(&sm1_tgt, &sm1_logits);
        let (sm2_ce, _) = ce_and_kl_f64(&sm2_tgt, &sm2_logits);
        let (lg1_ce, lg1_kl) = ce_and_kl_f64(&lg1_tgt, &lg1_logits);
        let (lg2_ce, lg2_kl) = ce_and_kl_f64(&lg2_tgt, &lg2_logits);
        let (lg3_ce, lg3_kl) = ce_and_kl_f64(&lg3_tgt, &lg3_logits);

        assert_eq!(stats.small_n, 2);
        assert!((stats.small_top1 - 0.5).abs() < 1e-6);
        assert!((stats.small_ce - f64::midpoint(sm1_ce, sm2_ce) as f32).abs() < 1e-5);

        assert_eq!(stats.large_n, 3);
        assert!((stats.large_top1 - (1.0 / 3.0)).abs() < 1e-6);
        assert!((stats.large_top3 - (2.0 / 3.0)).abs() < 1e-6);
        assert!((stats.large_ce - ((lg1_ce + lg2_ce + lg3_ce) / 3.0) as f32).abs() < 1e-5);
        assert!((stats.large_kl - ((lg1_kl + lg2_kl + lg3_kl) / 3.0) as f32).abs() < 1e-5);
        assert!(
            (stats.large_ce - stats.large_kl) > 0.25,
            "soft targets must have strictly non-zero entropy so KL < CE"
        );

        assert_eq!(stats.val_n, 6);
        // Every win_target is 0.0 or 1.0 and pred_pwin == 0.5 -> every Brier error is 0.25 exactly!
        assert!((stats.brier - 0.25).abs() < 1e-6);
        assert!((stats.mean_pwin - pred_pwin).abs() < 1e-6);
        assert!((stats.mean_win - 0.5).abs() < 1e-6);
        for &br in &stats.brier_by_arch {
            assert!((br - 0.25).abs() < 1e-6);
        }

        let z_targets = [0.2f32, -0.4, 0.8, 0.0, -0.6, 0.4];
        let exp_z_mse = z_targets
            .iter()
            .map(|&zt| (pred_z - zt).powi(2))
            .sum::<f32>()
            / z_targets.len() as f32;
        assert!((stats.z_mse - exp_z_mse).abs() < 1e-5);
    }

    #[test]
    fn evaluate_heldout_gate_matches_scalar_reference_on_random_net() {
        let net = SoloFastNet::deterministic_random(9001);
        let mut replay = VecDeque::new();
        for i in 0..16usize {
            let mut input_feat = [0.0f32; INPUT_DIM];
            // Two distinct rule feature blocks so both shared-rule & heterogeneous paths are exercised.
            input_feat[i % 2] = 1.0;
            input_feat[RULE_DIM + (i % 32)] = 0.5;
            let k = if i % 4 == 0 {
                0
            } else if i % 2 == 0 {
                5
            } else {
                12
            };
            let mut action_feats = Vec::with_capacity(k);
            let mut policy_target = Vec::with_capacity(k);
            for a in 0..k {
                let mut af = [0.0f32; ACTION_DIM];
                af[(a + i) % ACTION_DIM] = 1.0;
                action_feats.push(af);
                policy_target.push(if a == i % k {
                    0.7
                } else {
                    0.3 / (k - 1).max(1) as f32
                });
            }
            replay.push_back(SoloTrainingSample {
                input_feat,
                action_feats,
                policy_target,
                policy_weight: if k > 0 { 1.0 } else { 0.0 },
                z_target: if i % 2 == 0 { 0.5 } else { -0.5 },
                win_target: if i % 3 == 0 { 1.0 } else { 0.0 },
                root_pwin: 0.5,
                prog_target: 0.5,
                rem_turns_target: 0.5,
                archetype_idx: (i % 4) as u8,
            });
        }

        let stats = evaluate_heldout_gate(&net, &replay, 2);

        // Compute independent single-sample reference via `evaluate_with_logits`.
        let mut ref_brier = 0.0f64;
        let mut ref_zmse = 0.0f64;
        let mut ref_lg_ce = 0.0f64;
        let mut ref_lg_n = 0u32;
        for s in replay.iter().skip(2) {
            let ev = net.evaluate_with_logits(&s.input_feat, &s.action_feats);
            ref_brier += f64::from((ev.val_pwin - s.win_target).powi(2));
            ref_zmse += f64::from((ev.val_z - s.z_target).powi(2));
            if s.policy_weight > 0.5 && s.action_feats.len() > SMALL_K_BUCKET_MAX {
                ref_lg_n += 1;
                ref_lg_ce += s
                    .policy_target
                    .iter()
                    .zip(&ev.priors)
                    .map(|(&t, &p)| -f64::from(t) * f64::from(p.max(1e-8)).ln())
                    .sum::<f64>();
            }
        }
        assert_eq!(stats.val_n, 14);
        assert_eq!(stats.large_n, ref_lg_n);
        assert!((stats.brier - (ref_brier / 14.0) as f32).abs() < 1e-5);
        assert!((stats.z_mse - (ref_zmse / 14.0) as f32).abs() < 1e-5);
        assert!((stats.large_ce - (ref_lg_ce / f64::from(ref_lg_n)) as f32).abs() < 1e-5);
    }
}
