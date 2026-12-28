use super::axes::az_det;
use super::{V7Axes, V7LabRow};
use crate::eval::{ArenaMatchResult, SeatAgent, run_arena_match};
use crate::model::FastNet;
use lablife_rules::types::RulesetConfig;

/// Fits a 16-power Bradley-Terry log-strength vector from exact `(chosen, unchosen)` pair counts
/// and returns `(max - min)` log-strength spread (lower = healthier 16-power parity).
fn compute_power_bt_spread(pair_wins: &[[u32; 16]; 16]) -> f32 {
    let mut s = [1.0f64; 16];
    let prior = 0.5f64;
    for _ in 0..25 {
        let mut next = [1.0f64; 16];
        for i in 0..16 {
            let mut wins = prior;
            let mut denom = 0.0f64;
            for j in 0..16 {
                if i == j {
                    continue;
                }
                let wij = pair_wins[i][j] as f64;
                let wji = pair_wins[j][i] as f64;
                let nij = wij + wji;
                if nij > 0.0 {
                    wins += wij;
                    denom += nij / (s[i] + s[j]);
                }
            }
            next[i] = if denom > 1e-9 {
                (wins / denom).clamp(0.05, 20.0)
            } else {
                1.0
            };
        }
        let geom = next.iter().map(|v| v.ln()).sum::<f64>() / 16.0;
        let scale = (-geom).exp();
        for v in &mut next {
            *v *= scale;
        }
        s = next;
    }
    let logs: Vec<f64> = s.iter().map(|v| v.ln()).collect();
    let max_l = logs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let min_l = logs.iter().copied().fold(f64::INFINITY, f64::min);
    (max_l - min_l) as f32
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_v7_lab_row(
    wave: u8,
    id: &str,
    label: &str,
    axes: &V7Axes,
    players: usize,
    target: i16,
    games: usize,
    r_sym: ArenaMatchResult,
    r_ec: Option<&ArenaMatchResult>,
    r_cp: Option<&ArenaMatchResult>,
    r_mix: Option<&ArenaMatchResult>,
) -> V7LabRow {
    let (exp_rank, clb_rank, pol_rank, exp_minus_clb, clb_minus_pol, exp_vs_clb_wr) =
        if players == 2 {
            let (er, ec_c, ec_gap, wr_ec) = if let Some(r_ec) = r_ec {
                (
                    r_ec.avg_rank_scores[0],
                    Some(r_ec.avg_rank_scores[1]),
                    2.0 * r_ec.avg_rank_scores[0] - 1.0,
                    r_ec.win_rates[0],
                )
            } else {
                (0.5, None, 0.0, 0.5)
            };
            let (cp_c, pr, cp_gap) = if let Some(r_cp) = r_cp {
                (
                    Some(r_cp.avg_rank_scores[0]),
                    r_cp.avg_rank_scores[1],
                    2.0 * r_cp.avg_rank_scores[0] - 1.0,
                )
            } else {
                (None, 0.5, 0.0)
            };
            let cr = match (ec_c, cp_c) {
                (Some(a), Some(b)) => f32::midpoint(a, b),
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => 0.5,
            };
            (er, cr, pr, ec_gap, cp_gap, wr_ec)
        } else if let Some(r_mix) = r_mix {
            let (er, cr, pr, wr_ec, max_ec, max_cp) = match players {
                3 => (
                    r_mix.avg_rank_scores[0],
                    r_mix.avg_rank_scores[1],
                    r_mix.avg_rank_scores[2],
                    r_mix.win_rates[0] / (r_mix.win_rates[0] + r_mix.win_rates[1]).max(1e-6),
                    0.50f32,
                    0.50f32,
                ),
                4 => {
                    let c_avg = f32::midpoint(r_mix.avg_rank_scores[1], r_mix.avg_rank_scores[2]);
                    let c_wr = f32::midpoint(r_mix.win_rates[1], r_mix.win_rates[2]);
                    (
                        r_mix.avg_rank_scores[0],
                        c_avg,
                        r_mix.avg_rank_scores[3],
                        r_mix.win_rates[0] / (r_mix.win_rates[0] + c_wr).max(1e-6),
                        0.50f32,
                        0.50f32,
                    )
                }
                5 => {
                    let c_avg = f32::midpoint(r_mix.avg_rank_scores[1], r_mix.avg_rank_scores[2]);
                    let p_avg = f32::midpoint(r_mix.avg_rank_scores[3], r_mix.avg_rank_scores[4]);
                    let c_wr = f32::midpoint(r_mix.win_rates[1], r_mix.win_rates[2]);
                    (
                        r_mix.avg_rank_scores[0],
                        c_avg,
                        p_avg,
                        r_mix.win_rates[0] / (r_mix.win_rates[0] + c_wr).max(1e-6),
                        0.375f32,
                        0.50f32,
                    )
                }
                _ => {
                    let e_avg = f32::midpoint(r_mix.avg_rank_scores[0], r_mix.avg_rank_scores[1]);
                    let c_avg = f32::midpoint(r_mix.avg_rank_scores[2], r_mix.avg_rank_scores[3]);
                    let p_avg = f32::midpoint(r_mix.avg_rank_scores[4], r_mix.avg_rank_scores[5]);
                    let e_wr = f32::midpoint(r_mix.win_rates[0], r_mix.win_rates[1]);
                    let c_wr = f32::midpoint(r_mix.win_rates[2], r_mix.win_rates[3]);
                    (
                        e_avg,
                        c_avg,
                        p_avg,
                        e_wr / (e_wr + c_wr).max(1e-6),
                        0.40f32,
                        0.40f32,
                    )
                }
            };
            (er, cr, pr, (er - cr) / max_ec, (cr - pr) / max_cp, wr_ec)
        } else {
            (0.5, 0.5, 0.5, 0.0, 0.0, 0.5)
        };

    let fair = 1.0 / (players as f32);
    let max_seat_skew = r_sym
        .physical_seat_win_rates
        .iter()
        .map(|&w| (w - fair).abs())
        .fold(0.0f32, f32::max);
    let sym_n = if r_sym.games > 0 { r_sym.games } else { games };
    let seat_ev_mult = match players {
        2 => 1.00f32,
        3 => 1.25,
        4 => 1.40,
        5 => 1.50,
        _ => 1.60,
    };
    let null_seat_se = (fair * (1.0 - fair) / (sym_n.max(1) as f32)).sqrt() * seat_ev_mult;
    let shrunk_seat_skew = (max_seat_skew - null_seat_se).max(0.0);

    // 16-Power health metrics
    let mut play_rates = [0.0f32; 16];
    let mut max_fizzle = 0.0f32;
    for i in 0..16 {
        let held = r_sym.hand_turns_held_totals[i].max(1) as f32;
        play_rates[i] = (r_sym.hand_cards_played_totals[i] as f32) / held;
        // Measure TRUE involuntary fizzles (both card powers dead or dead chain) rather than
        // voluntary tactical no-op passes (e.g. picking dead Stealth on a Fork tile to avoid self-harm!).
        let used = r_sym.power_usage_totals[i] + r_sym.forced_power_fizzle_totals[i];
        if used >= 10 {
            let fz = (r_sym.forced_power_fizzle_totals[i] as f32) / (used as f32);
            if fz > max_fizzle {
                max_fizzle = fz;
            }
        }
    }
    let mean_play_rate = play_rates.iter().sum::<f32>() / 16.0;
    let min_hand_play_ratio = if mean_play_rate > 1e-6 {
        play_rates
            .iter()
            .copied()
            .fold(f32::INFINITY, f32::min)
            / mean_play_rate
    } else {
        1.0
    };
    let power_bt_spread = compute_power_bt_spread(&r_sym.power_pair_wins);

    let rpp = r_sym.avg_turns / (players as f32);
    let sd_plus_draw = (r_sym.sd_rate + r_sym.draw_rate).min(1.0);

    // Single source of truth: delegate 4-pillar scoring to `bayes_surrogate::score_cell_ai`
    let m_arr = [
        f64::from(exp_minus_clb),
        f64::from(clb_minus_pol),
        f64::from(r_sym.avg_kl_policy_prior),
        f64::from(r_sym.avg_q_spread),
        f64::from(r_sym.avg_turns),
        f64::from(r_sym.p95_turns),
        f64::from(r_sym.turns_cv),
        f64::from(sd_plus_draw),
        f64::from(r_sym.avg_late_lead_changes),
        f64::from(r_sym.second_half_close_tension),
        f64::from(r_sym.midpoint_leader_conversion_lift),
        f64::from(r_sym.avg_runner_up_margin),
        f64::from(r_sym.unclamped_punished_turn_rate),
        f64::from(r_sym.scoring_turn_rate),
        f64::from(shrunk_seat_skew),
        f64::from(min_hand_play_ratio),
        f64::from(max_fizzle),
        f64::from(power_bt_spread),
        f64::from(r_sym.void_rate_when_goal_live),
        f64::from(r_sym.dead_end_dodge_rate),
        f64::from(r_sym.avg_dead_ends),
        f64::from(r_sym.avg_voids),
    ];
    let ai_sc = lablife_lab::surrogate::score_cell_ai(&m_arr, players);
    let pillar_skill = ai_sc.sk as f32;
    let pillar_pacing = ai_sc.pc as f32;
    let pillar_arc = ai_sc.ar as f32;
    let pillar_fairness = ai_sc.fr as f32;

    // Hard Disqualification Gates (Carbon-audited!)
    let mut gate_failures = Vec::new();
    if sd_plus_draw > 0.20 {
        gate_failures.push(format!("SD+Draw {:.0}% > 20%", sd_plus_draw * 100.0));
    }
    if r_sym.void_rate_when_goal_live > 3.5 {
        gate_failures.push(format!(
            "Void-Live-Goal {:.1}/100t > 3.5",
            r_sym.void_rate_when_goal_live
        ));
    }
    if r_sym.dead_end_dodge_rate > 5.0 {
        gate_failures.push(format!(
            "DeadEnd-Dodge {:.1}/100t > 5.0",
            r_sym.dead_end_dodge_rate
        ));
    }
    if max_fizzle > 0.10 {
        gate_failures.push(format!("MaxFizzle {:.0}% > 10%", max_fizzle * 100.0));
    }
    let p95_gate = 108.0 + 4.0 * (players.saturating_sub(4) as f32);
    if r_sym.p95_turns > p95_gate {
        gate_failures.push(format!("p95 {:.0}t > {:.0}t", r_sym.p95_turns, p95_gate));
    }
    let rpp_gate = match players {
        2 => 10.0,
        3 => 8.0,
        4 => 6.5,
        5 => 5.5,
        _ => 4.8,
    };
    if rpp < rpp_gate {
        gate_failures.push(format!("Rounds/Player {rpp:.1} < {rpp_gate:.1}"));
    }

    let pareto_mean =
        0.30 * pillar_skill + 0.30 * pillar_pacing + 0.25 * pillar_arc + 0.15 * pillar_fairness;

    V7LabRow {
        wave,
        id: id.to_string(),
        label: label.to_string(),
        players,
        target,
        games_per_match: games,
        axes: axes.clone(),
        expert_rank_score: exp_rank,
        club_rank_score: clb_rank,
        policy_rank_score: pol_rank,
        exp_minus_clb_rank: exp_minus_clb,
        clb_minus_pol_rank: clb_minus_pol,
        exp_vs_clb_wr,
        avg_kl_policy_prior: r_sym.avg_kl_policy_prior,
        prior_top1_overthrown_rate: r_sym.prior_top1_overthrown_rate,
        avg_q_spread: r_sym.avg_q_spread,
        avg_turns: r_sym.avg_turns,
        rounds_per_player: rpp,
        p95_turns: r_sym.p95_turns,
        turns_cv: r_sym.turns_cv,
        sd_rate: r_sym.sd_rate,
        draw_rate: r_sym.draw_rate,
        avg_late_lead_changes: r_sym.avg_late_lead_changes,
        second_half_close_tension: r_sym.second_half_close_tension,
        midpoint_leader_conversion_lift: r_sym.midpoint_leader_conversion_lift,
        avg_runner_up_margin: r_sym.avg_runner_up_margin,
        endowment_loss_turn_rate: r_sym.endowment_loss_turn_rate,
        unclamped_punished_turn_rate: r_sym.unclamped_punished_turn_rate,
        void_rate_when_goal_live: r_sym.void_rate_when_goal_live,
        dead_end_dodge_rate: r_sym.dead_end_dodge_rate,
        constructive_turn_rate: r_sym.constructive_turn_rate,
        dual_purpose_turn_rate: r_sym.dual_purpose_turn_rate,
        pure_grief_turn_rate: r_sym.pure_grief_turn_rate,
        scoring_turn_rate: r_sym.scoring_turn_rate,
        command_damage_ratio: r_sym.command_damage_ratio,
        max_seat_skew,
        physical_seat_wrs: r_sym.physical_seat_win_rates,
        min_power_hand_play_ratio: min_hand_play_ratio,
        max_power_fizzle_rate: max_fizzle,
        power_bt_spread,
        avg_dead_ends: r_sym.avg_dead_ends,
        avg_voids: r_sym.avg_voids,
        avg_sanctuary_self: r_sym.avg_sanctuary_self,
        avg_sanctuary_perimeter: r_sym.avg_sanctuary_perimeter,
        avg_void_swaps: r_sym.avg_void_swaps,
        avg_void_keeps: r_sym.avg_void_keeps,
        pillar_skill,
        pillar_pacing,
        pillar_arc,
        pillar_fairness,
        pareto_mean,
        hard_gate_passed: gate_failures.is_empty(),
        gate_failures,
    }
}

/// Evaluates one `(ruleset, players, target)` config with 2-match CRN efficiency:
/// - Match 1: Symmetric `Club(32 sims, T=0.05)` for unbiased dynamics, physical seat skew & 16-power telemetry
/// - Match 2: Stratified Mixed-Tier (`Expert(112, T=0)` vs `Club(32, T=0)` vs `Policy(0, T=0)`) for continuous rank skill!
#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_v7_config_cell(
    net: &FastNet,
    wave: u8,
    id: &str,
    label: &str,
    axes: &V7Axes,
    ruleset: &RulesetConfig,
    players: usize,
    target: i16,
    games: usize,
) -> V7LabRow {
    let club_sym = az_det(net, 32, 1, 0.05);
    let sym_agents = vec![club_sym; players];
    let exp0 = az_det(net, 112, 1, 0.0);
    let clb0 = az_det(net, 32, 1, 0.0);
    let pol0 = az_det(net, 0, 1, 0.0);

    if players == 2 {
        let (r_sym, (r_ec, r_cp)) = rayon::join(
            || run_arena_match("crn-sym", &sym_agents, target, ruleset, None, games),
            || {
                rayon::join(
                    || run_arena_match("crn-ec", &[exp0, clb0], target, ruleset, None, games),
                    || run_arena_match("crn-cp", &[clb0, pol0], target, ruleset, None, games),
                )
            },
        );
        build_v7_lab_row(
            wave,
            id,
            label,
            axes,
            players,
            target,
            games,
            r_sym,
            Some(&r_ec),
            Some(&r_cp),
            None,
        )
    } else {
        let mixed_agents: Vec<SeatAgent<'_>> = match players {
            3 => vec![exp0, clb0, pol0],
            4 => vec![exp0, clb0, clb0, pol0],
            5 => vec![exp0, clb0, clb0, pol0, pol0],
            _ => vec![exp0, exp0, clb0, clb0, pol0, pol0],
        };
        let (r_sym, r_mix) = rayon::join(
            || run_arena_match("crn-sym", &sym_agents, target, ruleset, None, games),
            || run_arena_match("crn-mix", &mixed_agents, target, ruleset, None, games),
        );
        build_v7_lab_row(
            wave,
            id,
            label,
            axes,
            players,
            target,
            games,
            r_sym,
            None,
            None,
            Some(&r_mix),
        )
    }
}
