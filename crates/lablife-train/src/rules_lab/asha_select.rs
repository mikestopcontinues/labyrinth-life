use super::axes::RulesLabSpec;
use super::{RulesLabAxes, RulesLabRow};
use std::collections::{HashMap, HashSet};

fn rpp_gate_for_players(players: usize) -> f32 {
    match players {
        2 => 10.0,
        3 => 8.0,
        4 => 6.5,
        5 => 5.5,
        _ => 4.8,
    }
}

/// Calibrated BGG-Audience alignment proxy (`r = 0.90` overall, `r = 0.80` inside Choice+Physical-Only
/// vs `telemetryBridge.ts` `bggNorm100`) used alongside AI Pareto during ASHA pruning so high-BGG /
/// low-loss-aversion Pareto frontier configs are never dropped early.
fn bgg_proxy_score(arr: &[RulesLabRow], a: &RulesLabAxes) -> f32 {
    let n = arr.len().max(1) as f32;
    let mean_loss = arr
        .iter()
        .map(|r| r.unclamped_punished_turn_rate)
        .sum::<f32>()
        / n;
    let mean_sd = arr
        .iter()
        .map(RulesLabRow::effective_sd_or_draw_rate)
        .sum::<f32>()
        / n;
    let mean_vl = arr.iter().map(|r| r.void_rate_when_goal_live).sum::<f32>() / n;
    let mean_ded = arr.iter().map(|r| r.dead_end_dodge_rate).sum::<f32>() / n;
    let mean_skill = arr.iter().map(|r| r.exp_vs_clb_wr).sum::<f32>() / n;
    let mean_turns = arr.iter().map(|r| r.avg_turns).sum::<f32>() / n;
    let wait_pen_6p = arr
        .iter()
        .find(|r| r.players == 6)
        .map_or(0.0, |r| (r.avg_turns - 39.0).max(0.0) * 0.14);
    let rpp_short_2p = arr
        .iter()
        .find(|r| r.players == 2)
        .map_or(0.0, |r| (13.0 - r.rounds_per_player).max(0.0) * 0.15);

    let mut score = 93.8f32;
    if a.turn_order != "choice" {
        score -= 1.8;
    }
    if a.luck == "draw2-keep3" || a.luck == "draw3-keep3" {
        score += 1.0;
    }
    if a.luck == "draw3-keep3" {
        score += 0.35;
    }
    if a.sanctuary_slot == "know-how" {
        score += 0.35;
    }
    if a.know_how_override == "remove-only" {
        score += 0.35;
    }
    if a.hazard_move == "ricochet" {
        score -= 0.55;
    }
    if a.command == "pos3" {
        score += 0.45;
    } else if a.command == "canon5" {
        score -= 0.30;
    }
    score += 3.0 * (mean_skill - 0.55);
    score -= 3.2 * (mean_vl - 0.58).max(0.0);
    score -= 2.5 * mean_ded;
    score -= 10.0 * mean_loss;
    score -= 22.0 * mean_sd;
    score -= wait_pen_6p + rpp_short_2p + (mean_turns - 36.0).max(0.0) * 0.08;
    score
}

pub(super) fn select_asha_survivors(
    active_indices: &[usize],
    specs: &[RulesLabSpec],
    rows_by_spec: &HashMap<usize, Vec<RulesLabRow>>,
    rung_n: usize,
    keep_k: usize,
) -> Vec<usize> {
    #[derive(Clone)]
    struct Cand {
        si: usize,
        eligible: bool,
        ai_score: f32,
        bgg_proxy: f32,
        joint_proxy: f32,
    }

    if active_indices.len() <= keep_k {
        return active_indices.to_vec();
    }
    let early = rung_n <= 24;
    let sd_slack = if early {
        1.5 * (0.20f32 * 0.80 / (rung_n.max(1) as f32)).sqrt()
    } else {
        0.0
    };
    let p95_slack = if early {
        12.0 / ((rung_n as f32 / 12.0).max(1.0)).sqrt()
    } else {
        0.0
    };
    let rpp_slack = if early { 0.8 } else { 0.0 };

    let mut cands: Vec<Cand> = active_indices
        .iter()
        .filter_map(|&si| {
            let arr = rows_by_spec.get(&si)?;
            if arr.is_empty() {
                return None;
            }
            let catastrophic = arr.iter().any(|r| {
                r.effective_sd_or_draw_rate() > 0.40
                    || r.void_rate_when_goal_live > 6.0
                    || r.dead_end_dodge_rate > 8.0
                    || r.max_power_fizzle_rate > 0.18
            });
            let eligible = if early {
                let soft_pass = arr.iter().all(|r| {
                    let p95_lim = 108.0 + 4.0 * (r.players.saturating_sub(4) as f32) + p95_slack;
                    r.effective_sd_or_draw_rate() <= (0.20 + sd_slack)
                        && r.void_rate_when_goal_live <= 4.3
                        && r.dead_end_dodge_rate <= 6.0
                        && r.max_power_fizzle_rate <= 0.13
                        && r.p95_turns <= p95_lim
                        && r.rounds_per_player >= (rpp_gate_for_players(r.players) - rpp_slack)
                });
                !catastrophic
                    && (soft_pass
                        || arr.iter().filter(|r| r.hard_gate_passed).count() + 1 >= arr.len())
            } else {
                // Rung N >= 60: require strict okAll across all player counts (matching score_joint_audience.ts)
                !catastrophic && arr.iter().all(|r| r.hard_gate_passed)
            };
            let mean_p = arr.iter().map(|r| r.pareto_mean).sum::<f32>() / (arr.len() as f32);
            let min_p = arr
                .iter()
                .map(|r| r.pareto_mean)
                .fold(f32::INFINITY, f32::min);
            let mean_sk = arr.iter().map(|r| r.pillar_skill).sum::<f32>() / (arr.len() as f32);
            let ai_score = 0.75 * mean_p + 0.15 * min_p + 0.10 * mean_sk;
            let bgg_proxy = bgg_proxy_score(arr, &specs[si].axes);
            let joint_proxy = 0.55 * ai_score + 0.45 * bgg_proxy;
            Some(Cand {
                si,
                eligible,
                ai_score,
                bgg_proxy,
                joint_proxy,
            })
        })
        .collect();

    // 1. Preserve non-dominated (ai_score, bgg_proxy) Pareto frontier among eligible candidates first
    let mut picked: Vec<usize> = Vec::with_capacity(keep_k);
    let mut picked_set = HashSet::with_capacity(keep_k);
    let eligible_cands: Vec<&Cand> = cands.iter().filter(|c| c.eligible).collect();
    let mut pareto_front: Vec<&Cand> = eligible_cands
        .iter()
        .copied()
        .filter(|c| {
            !eligible_cands.iter().any(|o| {
                o.si != c.si
                    && o.ai_score >= c.ai_score
                    && o.bgg_proxy >= c.bgg_proxy
                    && (o.ai_score > c.ai_score || o.bgg_proxy > c.bgg_proxy)
            })
        })
        .collect();
    pareto_front.sort_by(|a, b| {
        b.joint_proxy
            .total_cmp(&a.joint_proxy)
            .then(specs[a.si].id.cmp(&specs[b.si].id))
    });
    for c in pareto_front {
        if picked.len() >= keep_k {
            break;
        }
        if picked_set.insert(c.si) {
            picked.push(c.si);
        }
    }

    // 2. Fill remaining survivor slots by eligible + BGG-aware joint_proxy
    cands.sort_by(|a, b| {
        b.eligible
            .cmp(&a.eligible)
            .then(b.joint_proxy.total_cmp(&a.joint_proxy))
            .then(specs[a.si].id.cmp(&specs[b.si].id))
    });
    for c in cands {
        if picked.len() >= keep_k {
            break;
        }
        if picked_set.insert(c.si) {
            picked.push(c.si);
        }
    }
    picked
}
