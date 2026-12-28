use super::gpu_step::SMALL_K_BUCKET_MAX;
use crate::selfplay::{
    SOLO_V7_ARCHETYPE_COUNT, SOLO_V7_ARCHETYPE_NAMES, SoloTrainingSample, solo_v7_eval_configs,
};
use anyhow::Result;
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::default_canonical_deck;
use lablife_solo_ai::{
    RULE_DIM, SoloFastNet, SoloFastWorkspace, SoloGumbelConfig, play_solo_game_with_net,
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
            (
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
            )
        })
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

pub(super) fn evaluate_four_archetypes(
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
            let res =
                play_solo_game_with_net(&seed, cfg.clone(), cards.clone(), net, search_cfg, act_seed);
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

pub(super) fn compute_oos_brier_by_arch(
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
            (
                (s.archetype_idx as usize).min(SOLO_V7_ARCHETYPE_COUNT - 1),
                err * err,
            )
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

pub(super) fn print_arch_line(prefix: &str, vals: &[f32; SOLO_V7_ARCHETYPE_COUNT]) {
    print!("{prefix}:");
    for (i, name) in SOLO_V7_ARCHETYPE_NAMES.iter().enumerate() {
        print!(" {name}={:.2}", vals[i]);
    }
    println!();
}
