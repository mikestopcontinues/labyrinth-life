use crate::selfplay;
use anyhow::{Context, Result};
use lablife_core::DeckGenerationConfig;
use lablife_rules::types::default_canonical_deck;
use lablife_solo_ai::{
    SoloAgentTier, SoloFastNet, SoloGumbelConfig, play_solo_game_with_net, summarize_results,
};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;

pub fn run_diagnose(
    model_path: &Path,
    shard_dir: Option<&Path>,
    max_round: usize,
    games: u32,
    az_sims: usize,
) -> Result<()> {
    let bytes = std::fs::read(model_path)
        .with_context(|| format!("read LLNN model {}", model_path.display()))?;
    let net = SoloFastNet::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("decode LLNN {}: {e}", model_path.display()))?;
    if let Some(sdir) = shard_dir {
        let samples = selfplay::load_solo_replay_shards(sdir, max_round, 500_000)?;
        let mut small_n = 0u32;
        let mut small_top1 = 0u32;
        let mut small_ce = 0.0f64;
        let mut large_n = 0u32;
        let mut large_top1 = 0u32;
        let mut large_top3 = 0u32;
        let mut large_ce = 0.0f64;
        let mut z_mse = 0.0f64;
        let mut brier = 0.0f64;
        let mut mean_pwin = 0.0f64;
        let mut mean_win = 0.0f64;

        let step = (samples.len() / 2000).max(1);
        let mut probed = 0u32;
        let mut arch_sm = [(0u32, 0u32, 0.0f64); 4];
        let mut arch_lg = [(0u32, 0u32, 0u32, 0.0f64); 4];
        let mut arch_val = [(0u32, 0.0f64, 0.0f64, 0.0f64); 4];
        let mut phase_stats: BTreeMap<(u8, u8), (u32, u32, u32, f64)> = BTreeMap::new();
        for s in samples.iter().step_by(step) {
            let ev = net.evaluate_with_logits(&s.input_feat, &s.action_feats);
            let k = s.action_feats.len();
            let ai = usize::from(s.archetype_idx).min(3);
            if s.policy_weight > 0.5 && k > 0 {
                let target_arg = s
                    .policy_target
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map_or(0, |(i, _)| i);
                let mut pred_order: Vec<usize> = (0..k).collect();
                pred_order.sort_by(|&a, &b| ev.priors[b].total_cmp(&ev.priors[a]));
                let ce: f64 = s
                    .policy_target
                    .iter()
                    .zip(&ev.priors)
                    .map(|(&t, &p)| -f64::from(t) * f64::from(p.max(1e-8)).ln())
                    .sum();
                let act_tag = (0..32u8)
                    .find(|&idx| s.action_feats[0][usize::from(idx)] > 0.5)
                    .unwrap_or(99);
                let pe = phase_stats
                    .entry((s.archetype_idx, act_tag))
                    .or_insert((0, 0, 0, 0.0));
                pe.0 += 1;
                if pred_order[0] == target_arg {
                    pe.1 += 1;
                }
                if pred_order.iter().take(3).any(|&i| i == target_arg) {
                    pe.2 += 1;
                }
                pe.3 += ce;
                if k <= 8 {
                    small_n += 1;
                    arch_sm[ai].0 += 1;
                    if pred_order[0] == target_arg {
                        small_top1 += 1;
                        arch_sm[ai].1 += 1;
                    }
                    small_ce += ce;
                    arch_sm[ai].2 += ce;
                } else {
                    large_n += 1;
                    arch_lg[ai].0 += 1;
                    if pred_order[0] == target_arg {
                        large_top1 += 1;
                        arch_lg[ai].1 += 1;
                    }
                    if pred_order.iter().take(3).any(|&i| i == target_arg) {
                        large_top3 += 1;
                        arch_lg[ai].2 += 1;
                    }
                    large_ce += ce;
                    arch_lg[ai].3 += ce;
                }
            }
            z_mse += f64::from((ev.val_z - s.z_target).powi(2));
            let br_i = f64::from((ev.val_pwin - s.win_target).powi(2));
            brier += br_i;
            mean_pwin += f64::from(ev.val_pwin);
            mean_win += f64::from(s.win_target);
            arch_val[ai].0 += 1;
            arch_val[ai].1 += br_i;
            arch_val[ai].2 += f64::from(ev.val_pwin);
            arch_val[ai].3 += f64::from(s.win_target);
            probed += 1;
        }
        let pd = f64::from(probed.max(1));
        println!(
            "=== Diagnose {} on {} ({probed} probed of {} samples) ===",
            model_path.display(),
            sdir.display(),
            samples.len()
        );
        println!(
            "Small K<=8 (n={small_n}): top1={:.1}% ce={:.3} | Large K>8 (n={large_n}): top1={:.1}% top3={:.1}% ce={:.3}",
            100.0 * f64::from(small_top1) / f64::from(small_n.max(1)),
            small_ce / f64::from(small_n.max(1)),
            100.0 * f64::from(large_top1) / f64::from(large_n.max(1)),
            100.0 * f64::from(large_top3) / f64::from(large_n.max(1)),
            large_ce / f64::from(large_n.max(1)),
        );
        println!(
            "Value: z_mse={:.4} brier={:.4} mean_pwin={:.3} vs true_win={:.3}",
            z_mse / pd,
            brier / pd,
            mean_pwin / pd,
            mean_win / pd
        );
        for ai in 0..4usize {
            let (sn, st1, sce) = arch_sm[ai];
            let (ln, lt1, lt3, lce) = arch_lg[ai];
            let (vn, vbr, vpw, vtw) = arch_val[ai];
            println!(
                "  [arch={:<13}] Sm(n={sn:>3}): top1={:>5.1}% ce={:.2} | Lg(n={ln:>3}): top1={:>5.1}% top3={:>5.1}% ce={:.2} | Br={:.4} p={:.2}/w={:.2}",
                selfplay::SOLO_V7_ARCHETYPE_NAMES[ai],
                100.0 * f64::from(st1) / f64::from(sn.max(1)),
                sce / f64::from(sn.max(1)),
                100.0 * f64::from(lt1) / f64::from(ln.max(1)),
                100.0 * f64::from(lt3) / f64::from(ln.max(1)),
                lce / f64::from(ln.max(1)),
                vbr / f64::from(vn.max(1)),
                vpw / f64::from(vn.max(1)),
                vtw / f64::from(vn.max(1)),
            );
        }
        for (&(ai, tag), &(cnt, t1, t3, ce)) in &phase_stats {
            if ai == 2 && cnt >= 5 {
                println!(
                    "    [patron tag={tag:>2}] n={cnt:>3} top1={:>5.1}% top3={:>5.1}% ce={:.3}",
                    100.0 * f64::from(t1) / f64::from(cnt),
                    100.0 * f64::from(t3) / f64::from(cnt),
                    ce / f64::from(cnt),
                );
            }
        }
    } else {
        println!(
            "=== Diagnose {} (games={games}, az_sims={az_sims}) ===",
            model_path.display()
        );
    }

    let (cards, _) = default_canonical_deck("solo-canonical-v1", DeckGenerationConfig::default())
        .map_err(|e| anyhow::anyhow!("deck error: {e}"))?;
    let mut mean_w = 0.0f64;
    let search_cfg = if az_sims > 0 {
        SoloGumbelConfig::eval_az(az_sims)
    } else {
        SoloGumbelConfig::policy_only()
    };
    let tier = if az_sims > 0 {
        SoloAgentTier::AlphaZero
    } else {
        SoloAgentTier::NeuralPolicy
    };
    let tag = if az_sims > 0 {
        format!("AZ({az_sims})")
    } else {
        "Pol   ".to_string()
    };
    for (ai, cfg) in selfplay::solo_v7_eval_configs() {
        let res: Result<Vec<_>, String> = (0..games)
            .into_par_iter()
            .map(|i| {
                play_solo_game_with_net(
                    &format!("diag:{ai}:{i}"),
                    cfg.clone(),
                    cards.clone(),
                    &net,
                    search_cfg,
                    0x9001_u64.wrapping_add(u64::from(i) * 97 + u64::from(ai) * 17),
                )
            })
            .collect();
        let res = res.map_err(|e| anyhow::anyhow!(e))?;
        let sum = summarize_results(&cfg, tier, &res);
        mean_w += f64::from(sum.win_rate);
        println!(
            "  {tag} {:<14} | W={:>4.0}% prog={:.2} T={:>4.1} stall={:>3.0}% rot={:>3.0}% CC={:>3.0}% defeats={:?}",
            selfplay::SOLO_V7_ARCHETYPE_NAMES[ai as usize],
            sum.win_rate * 100.0,
            sum.avg_progress_norm,
            sum.avg_turns,
            sum.stall_rotary_rate * 100.0,
            sum.pure_rotary_rate * 100.0,
            sum.charm_cmd_pick_rate * 100.0,
            sum.defeat_reasons
        );
    }
    println!(
        "  >>> Mean {tag} win across 4 solo-v7 finalists: {:.1}%",
        100.0 * mean_w / selfplay::SOLO_V7_ARCHETYPE_COUNT as f64
    );
    Ok(())
}
