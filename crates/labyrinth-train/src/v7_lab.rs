use crate::eval::{run_arena_match, SeatAgent};
use crate::model::FastNet;
use labyrinth_ai::heuristic::AiDifficulty;
use labyrinth_ai::mcts::MctsConfig;
use labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS;
use labyrinth_rules::types::{
    BoardModifyScope, CommandController, CommandMode, DevianceMode, HazardMoveMode, KnowHowMode,
    LuckMode, PlaymatRimMode, RulesetConfig, SanctuaryMode, TurnOrderMode, VoidBehavior,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V7Axes {
    pub board: String,
    pub turn_order: String,
    pub hazards: String,
    pub void_rule: String,
    pub hazard_move: String,
    pub luck: String,
    pub sanctuary_slot: String,
    pub sanctuary_mode: String,
    pub command: String,
    pub rules_weight: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V7LabRow {
    pub wave: u8,
    pub id: String,
    pub label: String,
    pub players: usize,
    pub target: i16,
    pub games_per_match: usize,
    pub axes: V7Axes,
    // Pillar 1: Skill & Tactical Discovery (matched T=0.0 Plackett-Luce / rank skill!)
    pub expert_rank_score: f32,
    pub club_rank_score: f32,
    pub policy_rank_score: f32,
    pub exp_minus_clb_rank: f32,
    pub clb_minus_pol_rank: f32,
    pub exp_vs_clb_wr: f32,
    pub avg_kl_policy_prior: f32,
    pub prior_top1_overthrown_rate: f32,
    pub avg_q_spread: f32,
    // Pillar 2: Duration, Rounds/Player & Tail Stability
    pub avg_turns: f32,
    pub rounds_per_player: f32,
    pub p95_turns: f32,
    pub turns_cv: f32,
    pub sd_rate: f32,
    pub draw_rate: f32,
    // Pillar 3: Arc, Climax, Loss-Aversion & Trade-Off Coherence
    pub avg_late_lead_changes: f32,
    pub second_half_close_tension: f32,
    pub midpoint_leader_conversion_lift: f32,
    pub avg_runner_up_margin: f32,
    pub endowment_loss_turn_rate: f32,
    pub unclamped_punished_turn_rate: f32,
    pub void_rate_when_goal_live: f32,
    pub dead_end_dodge_rate: f32,
    pub constructive_turn_rate: f32,
    pub dual_purpose_turn_rate: f32,
    pub pure_grief_turn_rate: f32,
    pub command_damage_ratio: f32,
    // Pillar 4: Physical Seat Fairness & 16-Power Health
    pub max_seat_skew: f32,
    pub physical_seat_wrs: Vec<f32>,
    pub min_power_hand_play_ratio: f32,
    pub max_power_fizzle_rate: f32,
    pub power_bt_spread: f32,
    // Extra diagnostics
    pub avg_dead_ends: f32,
    pub avg_voids: f32,
    pub avg_sanctuary_self: f32,
    pub avg_sanctuary_perimeter: f32,
    pub avg_void_swaps: f32,
    pub avg_void_keeps: f32,
    // 4-Pillar Pareto Scores (0..100 each) + Hard Feasibility Gates
    pub pillar_skill: f32,
    pub pillar_pacing: f32,
    pub pillar_arc: f32,
    pub pillar_fairness: f32,
    pub pareto_mean: f32,
    pub hard_gate_passed: bool,
    pub gate_failures: Vec<String>,
}

fn az_det(net: &FastNet, sims: usize, dets: usize, temp: f32) -> SeatAgent<'_> {
    SeatAgent::AlphaZero {
        net,
        cfg: MctsConfig {
            simulations: sims,
            determinizations: dets,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: temp,
            use_gumbel: sims >= 4,
            gumbel_top_k: if sims <= 40 { 8 } else { 16 },
            gumbel_noise: false,
            prune_policy_target: false,
        },
    }
}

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

fn band(v: f32, lo: f32, hi: f32, slack: f32) -> f32 {
    if v >= lo && v <= hi {
        1.0
    } else if v < lo {
        (1.0 - (lo - v) / slack).clamp(0.0, 1.0)
    } else {
        (1.0 - (v - hi) / slack).clamp(0.0, 1.0)
    }
}

/// Evaluates one `(ruleset, players, target)` config with 2-match CRN efficiency:
/// - Match 1: Symmetric `Club(28 sims, T=0.05)` for unbiased dynamics, physical seat skew & 16-power telemetry
/// - Match 2: Stratified Mixed-Tier (`Expert(96, T=0)` vs `Club(24, T=0)` vs `Policy(0, T=0)`) for continuous rank skill!
fn evaluate_v7_config_cell(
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
    let r_sym = run_arena_match("crn-sym", &sym_agents, target, ruleset, None, games);

    let exp0 = az_det(net, 112, 1, 0.0);
    let clb0 = az_det(net, 32, 1, 0.0);
    let pol0 = az_det(net, 0, 1, 0.0);

    let (exp_rank, clb_rank, pol_rank, exp_minus_clb, clb_minus_pol, exp_vs_clb_wr) =
        if players == 2 {
            // Direct head-to-head full-N CRN matches so Expert vs Club and Club vs Policy
            // are measured cleanly on [-1, 1] without cross-match algebraic cancellation!
            let r_ec = run_arena_match("crn-ec", &[exp0, clb0], target, ruleset, None, games);
            let r_cp = run_arena_match("crn-cp", &[clb0, pol0], target, ruleset, None, games);
            let er = r_ec.avg_rank_scores[0];
            let cr = 0.5 * (r_ec.avg_rank_scores[1] + r_cp.avg_rank_scores[0]);
            let pr = r_cp.avg_rank_scores[1];
            let ec_gap = 2.0 * r_ec.avg_rank_scores[0] - 1.0;
            let cp_gap = 2.0 * r_cp.avg_rank_scores[0] - 1.0;
            (er, cr, pr, ec_gap, cp_gap, r_ec.win_rates[0])
        } else {
            let mixed_agents: Vec<SeatAgent<'_>> = match players {
                3 => vec![exp0, clb0, pol0],
                4 => vec![exp0, clb0, clb0, pol0],
                5 => vec![exp0, clb0, clb0, pol0, pol0],
                _ => vec![exp0, exp0, clb0, clb0, pol0, pol0],
            };
            let r_mix = run_arena_match("crn-mix", &mixed_agents, target, ruleset, None, games);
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
                    let c_avg = 0.5 * (r_mix.avg_rank_scores[1] + r_mix.avg_rank_scores[2]);
                    let c_wr = 0.5 * (r_mix.win_rates[1] + r_mix.win_rates[2]);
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
                    let c_avg = 0.5 * (r_mix.avg_rank_scores[1] + r_mix.avg_rank_scores[2]);
                    let p_avg = 0.5 * (r_mix.avg_rank_scores[3] + r_mix.avg_rank_scores[4]);
                    let c_wr = 0.5 * (r_mix.win_rates[1] + r_mix.win_rates[2]);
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
                    let e_avg = 0.5 * (r_mix.avg_rank_scores[0] + r_mix.avg_rank_scores[1]);
                    let c_avg = 0.5 * (r_mix.avg_rank_scores[2] + r_mix.avg_rank_scores[3]);
                    let p_avg = 0.5 * (r_mix.avg_rank_scores[4] + r_mix.avg_rank_scores[5]);
                    let e_wr = 0.5 * (r_mix.win_rates[0] + r_mix.win_rates[1]);
                    let c_wr = 0.5 * (r_mix.win_rates[2] + r_mix.win_rates[3]);
                    (e_avg, c_avg, p_avg, e_wr / (e_wr + c_wr).max(1e-6), 0.40f32, 0.40f32)
                }
            };
            // Scale-invariant normalized rank gap in [-1, 1] matching 2P head-to-head scale!
            (er, cr, pr, (er - cr) / max_ec, (cr - pr) / max_cp, wr_ec)
        };

    let fair = 1.0 / (players as f32);
    let max_seat_skew = r_sym
        .physical_seat_win_rates
        .iter()
        .map(|&w| (w - fair).abs())
        .fold(0.0f32, f32::max);
    let null_seat_se = (fair * (1.0 - fair) / (games.max(1) as f32)).sqrt();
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
    let sd_plus_draw = r_sym.sd_rate + r_sym.draw_rate;

    // 4-Pillar Pareto Scores (each 0..100, transparent and un-conflated!)
    // Pillar 1: Skill & Tactical Discovery (monotone saturating ramps — never penalize strong skill!)
    let s_ec = ((exp_minus_clb - 0.08) / 0.42).clamp(0.0, 1.0);
    let s_cp = ((clb_minus_pol - 0.12) / 0.48).clamp(0.0, 1.0);
    let s_kl = band(r_sym.avg_kl_policy_prior, 0.08, 0.55, 0.15);
    let norm_qs = r_sym.avg_q_spread * (players as f32) * 0.5;
    let s_qs = band(norm_qs, 0.025, 0.25, 0.025);
    let pillar_skill = (s_ec * 35.0 + s_cp * 25.0 + s_kl * 20.0 + s_qs * 20.0).clamp(0.0, 100.0);

    // Pillar 2: Duration, Rounds/Player & Tail Stability
    let (rpp_lo, rpp_hi) = match players {
        2 => (14.0, 24.0),
        3 => (11.0, 18.0),
        4 => (9.0, 15.0),
        5 => (7.5, 13.0),
        _ => (6.5, 11.0),
    };
    let s_tot_t = band(r_sym.avg_turns, 34.0, 58.0, 24.0);
    let s_rpp = band(rpp, rpp_lo, rpp_hi, 6.0);
    let p95_knee = 72.0 + 5.0 * (players.saturating_sub(4) as f32);
    let s_p95 = (1.0 - (r_sym.p95_turns - p95_knee).max(0.0) / 40.0).clamp(0.0, 1.0);
    let s_cv = (1.0 - (r_sym.turns_cv - 0.32).max(0.0) / 0.30).clamp(0.0, 1.0);
    let s_clean = (1.0 - (sd_plus_draw - 0.05).max(0.0) / 0.25).clamp(0.0, 1.0);
    let pillar_pacing =
        (s_tot_t * 24.0 + s_rpp * 20.0 + s_p95 * 16.0 + s_cv * 12.0 + s_clean * 28.0)
            .clamp(0.0, 100.0);

    // Pillar 3: Arc, Climax, Low-Futility Flow & Coherent Trade-Offs
    let s_late_lc = band(r_sym.avg_late_lead_changes, 1.2, 5.5, 2.0);
    let s_close = band(r_sym.second_half_close_tension, 0.30, 0.85, 0.25);
    let s_mid = band(r_sym.midpoint_leader_conversion_lift, 1.30, 2.30, 0.70);
    let s_ru = (1.0 - (r_sym.avg_runner_up_margin - 0.22).max(0.0) / 0.30).clamp(0.0, 1.0);
    let s_loss = (1.0 - (r_sym.unclamped_punished_turn_rate - 0.32).max(0.0) / 0.35).clamp(0.0, 1.0);
    let s_dual = ((2.0 * r_sym.dual_purpose_turn_rate + r_sym.constructive_turn_rate) - 0.20)
        .clamp(0.0, 0.55)
        / 0.55;
    let pillar_arc = (s_late_lc * 22.0
        + s_close * 20.0
        + s_mid * 18.0
        + s_ru * 15.0
        + s_loss * 15.0
        + s_dual * 10.0)
        .clamp(0.0, 100.0);

    // Pillar 4: Seat & 16-Power Fairness (calibrated to Greed-as-Lust-battery hand-play floor & true involuntary fizzles!)
    let s_seat = (1.0 - (shrunk_seat_skew - 0.04).max(0.0) / 0.16).clamp(0.0, 1.0);
    let s_hp = ((min_hand_play_ratio - 0.18) / 0.18).clamp(0.0, 1.0);
    let s_fz = (1.0 - (max_fizzle - 0.02).max(0.0) / 0.10).clamp(0.0, 1.0);
    let s_bt = (1.0 - (power_bt_spread - 1.5).max(0.0) / 2.5).clamp(0.0, 1.0);
    let pillar_fairness = (s_seat * 30.0 + s_hp * 25.0 + s_fz * 25.0 + s_bt * 20.0).clamp(0.0, 100.0);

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
        gate_failures.push(format!("Rounds/Player {:.1} < {:.1}", rpp, rpp_gate));
    }

    let pareto_mean = 0.30 * pillar_skill + 0.30 * pillar_pacing + 0.25 * pillar_arc + 0.15 * pillar_fairness;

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

/// Per-axis Evaluator Calibration Gate: verifies AlphaZero v7 (`Club 48 sims Gumbel-16, T=0`) beats debiased
/// `Heuristic(Hard)` by >= 65% AND maintains consistent midgame value Brier error (`< 0.18`) across EVERY active v7 slice.
pub fn run_v7_calibration(net: &FastNet, games: usize) {
    let az32 = az_det(net, 48, 1, 0.0);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);

    let mk = |f: fn(&mut RulesetConfig)| -> RulesetConfig {
        let mut r = RulesetConfig::canonical();
        r.match_points = 3;
        r.board_modify_scope = BoardModifyScope::AnyBoard;
        f(&mut r);
        r
    };

    let slices: Vec<(&str, i16, RulesetConfig)> = vec![
        ("1. Canonical Baseline (T=7)", 7, RulesetConfig::canonical()),
        ("2. Open · Move-First · Canon (-1/-1/0)", 11, mk(|_| {})),
        (
            "3. Open · PlayMovePower · Physical (0/-1/-1)",
            14,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::PlayMovePower;
                r.mismatch_points = 0;
                r.dead_end_penalty = -1;
                r.void_points = -1;
            }),
        ),
        (
            "4. Open · Choice · All3 (-1/-1/-1) · OptSwap · Ricochet",
            14,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                r.void_points = -1;
                r.void_behavior = VoidBehavior::OptionalSwap;
                r.hazard_move_mode = HazardMoveMode::Ricochet;
            }),
        ),
        (
            "5. Open · Mismatch (-1/0/0) · OptSwap (0-pt Void)",
            13,
            mk(|r| {
                r.dead_end_penalty = 0;
                r.void_points = 0;
                r.void_behavior = VoidBehavior::OptionalSwap;
            }),
        ),
        (
            "6. Sanc(PerimOnly)→KH · Luck D2K3 · Cmd Pos3",
            13,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                r.know_how_mode = KnowHowMode::Sanctuary;
                r.sanctuary_mode = SanctuaryMode::PerimeterOnly;
                r.luck_mode = LuckMode::Draw2Keep3;
                r.command_mode = CommandMode::PositionalOnly;
                r.command_steps = 3;
            }),
        ),
        (
            "7. Sanc(Perim+Inhab)→Dev · KH Draw1 · Luck D3K3 · Cmd Target5",
            13,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::PlayMovePower;
                r.deviance_mode = DevianceMode::Sanctuary;
                r.know_how_mode = KnowHowMode::RemoveAndDraw;
                r.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;
                r.luck_mode = LuckMode::Draw3Keep3;
                r.command_controller = CommandController::TargetPlayer;
            }),
        ),
        (
            "8. Sanc(Self+Perim)→KH · Luck Replace · Cmd Canon5",
            12,
            mk(|r| {
                r.know_how_mode = KnowHowMode::Sanctuary;
                r.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
                r.luck_mode = LuckMode::DiscardAndDraw;
            }),
        ),
        (
            "9. Play Mat 9-Loop (Choice)",
            14,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                r.infinite_playmat = true;
                r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
            }),
        ),
        (
            "10. Play Mat 18-Loop (PlayMovePower)",
            13,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::PlayMovePower;
                r.infinite_playmat = true;
                r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                r.playmat_rim_mode = PlaymatRimMode::Full18Loops;
            }),
        ),
        (
            "11. Play Mat 0-Loop Open Rim (Move-First)",
            9,
            mk(|r| {
                r.infinite_playmat = true;
                r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                r.playmat_rim_mode = PlaymatRimMode::NoLoops;
            }),
        ),
    ];

    println!("=== AlphaZero v7 Per-Slice Evaluator Calibration Audit (AZ-48 Gumbel-16 T=0 vs Hard, {games}g/slice) ===");
    let mut pass_cnt = 0usize;
    for (name, tgt, rs) in &slices {
        let r_vs_h = run_arena_match("cal-h", &[az32, hard], *tgt, rs, None, games);
        let r_sym = run_arena_match("cal-s", &[az32, az32], *tgt, rs, None, games);
        let wr = r_vs_h.win_rates[0] * 100.0;
        let ok = wr >= 65.0;
        if ok {
            pass_cnt += 1;
        }
        println!(
            "  {:<62} | vs Hard {:>5.1}% [{}] | Brier {:.3} | KL {:.3} | Q-Spr {:.3} | {:.1}t",
            name,
            wr,
            if ok { "PASS" } else { "WARN" },
            r_sym.midgame_value_brier,
            r_sym.avg_kl_policy_prior,
            r_sym.avg_q_spread,
            r_sym.avg_turns
        );
    }
    println!("Calibration Gate: {pass_cnt}/{} slices >= 65% vs debiased Hard", slices.len());
}

struct V7Spec {
    id: String,
    label: String,
    axes: V7Axes,
    ruleset: RulesetConfig,
    targets_by_p: [i16; 7], // indexed by player count 2..=6
}

fn schedule_targets(to: &str, hz: &str) -> [i16; 7] {
    let turn_order = match to {
        "move-first" => TurnOrderMode::MoveThenPlay,
        "play-move-power" => TurnOrderMode::PlayMovePower,
        _ => TurnOrderMode::ChoicePerTurn,
    };
    let (mp, de, vp) = match hz {
        "physical-only" => (0, -1, -1),
        "mismatch-only" => (-1, 0, 0),
        "all-three" => (-1, -1, -1),
        _ => (-1, -1, 0),
    };
    // Empirical velocity calibration within self-play's trained [-2, +2] target jitter:
    // - Move-First: -2 on 2P..4P, -1 on 5P (7/8/9/10), +1 on 6P (8/8/9/10) so 5P/6P clear rpp_gate cleanly!
    // - PlayMovePower: -1 on 4P (fixing Wave 1A's 60.3t/21.6% SD outlier -> ~48t/<10% SD)!
    // - Choice: +2 extra (2P..5P), +3 on 6P (12/13/14/15 -> ~34t / 5.6 rpp)!
    let mut out = [0i16; 7];
    for p in 2..=6 {
        let vel_adj: i16 = match (to, p) {
            ("move-first", 6) => 1,
            ("move-first", 5) => -1,
            ("move-first", _) => -2,
            ("play-move-power", 4) => -1,
            ("choice", 6) => 3,
            ("choice", _) => 2,
            _ => 0,
        };
        out[p] = (crate::selfplay::v7_target_points(p, turn_order, mp, de, vp) + vel_adj)
            .clamp(7, 18);
    }
    out
}

fn build_ruleset_from_axes(axes: &V7Axes) -> RulesetConfig {
    let mut r = RulesetConfig::canonical();
    r.match_points = 3;
    r.board_modify_scope = BoardModifyScope::AnyBoard;
    r.turn_order_mode = match axes.turn_order.as_str() {
        "move-first" => TurnOrderMode::MoveThenPlay,
        "play-move-power" => TurnOrderMode::PlayMovePower,
        _ => TurnOrderMode::ChoicePerTurn,
    };
    match axes.hazards.as_str() {
        "canonical" => { r.mismatch_points = -1; r.dead_end_penalty = -1; r.void_points = 0; }
        "all-three" => { r.mismatch_points = -1; r.dead_end_penalty = -1; r.void_points = -1; }
        "mismatch-only" => { r.mismatch_points = -1; r.dead_end_penalty = 0; r.void_points = 0; }
        "physical-only" => { r.mismatch_points = 0; r.dead_end_penalty = -1; r.void_points = -1; }
        other => panic!("unknown hazards: {other}"),
    }
    r.void_behavior = match axes.void_rule.as_str() {
        "optional-swap" => VoidBehavior::OptionalSwap,
        _ => VoidBehavior::ReplaceGoal,
    };
    r.hazard_move_mode = match axes.hazard_move.as_str() {
        "ricochet" => HazardMoveMode::Ricochet,
        _ => HazardMoveMode::StopOnHazard,
    };
    r.luck_mode = match axes.luck.as_str() {
        "draw2-keep3" => LuckMode::Draw2Keep3,
        "draw3-keep3" => LuckMode::Draw3Keep3,
        _ => LuckMode::DiscardAndDraw,
    };
    let sm = match axes.sanctuary_mode.as_str() {
        "perim-only" => SanctuaryMode::PerimeterOnly,
        "perim-inhab" => SanctuaryMode::PerimeterAndInhabitants,
        "self-and-perim" => SanctuaryMode::SelfAndPerimeter,
        _ => SanctuaryMode::PerimeterOnly,
    };
    match axes.sanctuary_slot.as_str() {
        "know-how" => {
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.sanctuary_mode = sm;
        }
        "deviance" => {
            r.deviance_mode = DevianceMode::Sanctuary;
            r.know_how_mode = KnowHowMode::RemoveAndDraw;
            r.sanctuary_mode = sm;
        }
        _ => {}
    }
    match axes.command.as_str() {
        "pos3" => {
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 3;
        }
        "target5" => {
            r.command_controller = CommandController::TargetPlayer;
        }
        _ => {}
    }
    if axes.board != "open" {
        r.infinite_playmat = true;
        r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
        r.playmat_rim_mode = match axes.board.as_str() {
            "pm9" => PlaymatRimMode::Half9Loops,
            "pm18" => PlaymatRimMode::Full18Loops,
            "pm0" => PlaymatRimMode::NoLoops,
            other => panic!("unknown board: {other}"),
        };
    }
    r
}

fn count_rules_weight(a: &V7Axes) -> u8 {
    let mut w = 0u8;
    if a.turn_order != "move-first" { w += 1; }
    if a.hazards != "canonical" { w += 1; }
    if a.void_rule != "auto-replace" { w += 1; }
    if a.hazard_move != "stop" { w += 1; }
    if a.luck != "replace-hand" { w += 1; }
    if a.sanctuary_slot != "none" { w += 1; }
    if a.command != "canon5" { w += 1; }
    w
}

fn make_spec(axes: V7Axes) -> V7Spec {
    let targets_by_p = schedule_targets(&axes.turn_order, &axes.hazards);
    let ruleset = build_ruleset_from_axes(&axes);
    let id = format!(
        "{}-{}-{}-{}-{}-{}-{}-{}-{}",
        axes.board,
        axes.turn_order,
        axes.hazards,
        axes.void_rule,
        axes.hazard_move,
        axes.luck,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.command
    );
    let label = format!(
        "{} · {} · {} · {} · {} · Luck:{} · Sanc:{}/{} · Cmd:{}",
        axes.board,
        axes.turn_order,
        axes.hazards,
        axes.void_rule,
        axes.hazard_move,
        axes.luck,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.command
    );
    V7Spec {
        id,
        label,
        axes,
        ruleset,
        targets_by_p,
    }
}

/// Runs the v7 High-Precision Base-Game-First Lab:
/// - `wave = 10` (Wave 1A): Exhaustive `3 Luck × 7 Sanctuary × 3 Command × 2 TurnOrder = 126` Open-Table Power Factorial (`N=24` CRN)
/// - `wave = 1`  (Wave 1B): Exhaustive `3 TurnOrder × 4 Hazards × 2 Void × 2 HazardMove × 3 Top Power Pkgs = 144` Open-Table Mechanics Factorial (`N=28` CRN)
/// - `wave = 2`  (Wave 2):  Top 36 Open-Table Survivors promoted from `--from-wave` to `N=80` CRN (`{2P, 4P, 6P}`)
/// - `wave = 3`  (Wave 3):  Top 8 Open-Table Finalists promoted from `--from-wave` to `N=200` CRN across `{2P, 3P, 4P, 5P, 6P}` × `{Open, PM9, PM18, PM0}`!
pub fn run_v7_lab(
    net: &FastNet,
    wave: u8,
    games: usize,
    from_wave_path: Option<&Path>,
    top_power_pkgs_csv: Option<&str>,
    out_path: &Path,
) {
    let mut specs: Vec<V7Spec> = Vec::new();
    let p_counts: Vec<usize> = if wave == 3 {
        vec![2, 3, 4, 5, 6]
    } else {
        vec![2, 4, 6]
    };

    match wave {
        10 => {
            // Wave 1A: 100% exhaustive 3 TurnOrder × 3 Luck × 7 Sanctuary × 3 Command = 189 Open-Table power combos!
            let sanc_states: &[(&str, &str)] = &[
                ("none", "none"),
                ("know-how", "perim-only"),
                ("know-how", "perim-inhab"),
                ("know-how", "self-and-perim"),
                ("deviance", "perim-only"),
                ("deviance", "perim-inhab"),
                ("deviance", "self-and-perim"),
            ];
            for &to in &["move-first", "play-move-power", "choice"] {
                for &luck in &["replace-hand", "draw2-keep3", "draw3-keep3"] {
                    for &(slot, sm) in sanc_states {
                        for &cmd in &["canon5", "pos3", "target5"] {
                            let mut ax = V7Axes {
                                board: "open".into(),
                                turn_order: to.into(),
                                hazards: "canonical".into(),
                                void_rule: "auto-replace".into(),
                                hazard_move: "stop".into(),
                                luck: luck.into(),
                                sanctuary_slot: slot.into(),
                                sanctuary_mode: sm.into(),
                                command: cmd.into(),
                                rules_weight: 0,
                            };
                            ax.rules_weight = count_rules_weight(&ax);
                            specs.push(make_spec(ax));
                        }
                    }
                }
            }
        }
        1 => {
            // Wave 1B: 100% exhaustive 3 TurnOrder × 4 Hazards × 2 Void × 2 HazardMove × 3 Top Power Pkgs = 144 Open-Table configs!
            // Power packages can be overridden via `--power-pkgs "luck:slot:sm:cmd,..."` from Wave 1A winners!
            let pkgs: Vec<(String, String, String, String)> = if let Some(csv) = top_power_pkgs_csv {
                csv.split(',')
                    .map(|entry| {
                        let p: Vec<&str> = entry.split(':').collect();
                        assert_eq!(p.len(), 4, "expected luck:slot:sm:cmd in --power-pkgs");
                        (p[0].into(), p[1].into(), p[2].into(), p[3].into())
                    })
                    .collect()
            } else {
                vec![
                    ("replace-hand".into(), "none".into(), "none".into(), "canon5".into()),
                    ("draw2-keep3".into(), "know-how".into(), "perim-only".into(), "pos3".into()),
                    ("draw2-keep3".into(), "deviance".into(), "perim-only".into(), "pos3".into()),
                ]
            };
            for &to in &["move-first", "play-move-power", "choice"] {
                for &hz in &["canonical", "all-three", "mismatch-only", "physical-only"] {
                    for &vd in &["auto-replace", "optional-swap"] {
                        for &hm in &["stop", "ricochet"] {
                            for (luck, slot, sm, cmd) in &pkgs {
                                let mut ax = V7Axes {
                                    board: "open".into(),
                                    turn_order: to.into(),
                                    hazards: hz.into(),
                                    void_rule: vd.into(),
                                    hazard_move: hm.into(),
                                    luck: luck.clone(),
                                    sanctuary_slot: slot.clone(),
                                    sanctuary_mode: sm.clone(),
                                    command: cmd.clone(),
                                    rules_weight: 0,
                                };
                                ax.rules_weight = count_rules_weight(&ax);
                                specs.push(make_spec(ax));
                            }
                        }
                    }
                }
            }
        }
        2 | 3 => {
            let src_path = from_wave_path.expect("Wave 2/3 requires --from-wave <json>");
            let raw = std::fs::read_to_string(src_path).expect("read --from-wave JSON");
            let prev_rows: Vec<V7LabRow> = serde_json::from_str(&raw).expect("parse prev wave JSON");
            let promoted = select_promoted_axes(&prev_rows, wave);
            let ch_cnt = promoted.iter().filter(|a| a.turn_order == "choice").count();
            let pmp_cnt = promoted.iter().filter(|a| a.turn_order == "play-move-power").count();
            let mf_cnt = promoted.iter().filter(|a| a.turn_order == "move-first").count();
            println!(
                "  Promoted {} Open-Table configs to Wave {wave} (choice={ch_cnt}, play-move-power={pmp_cnt}, move-first={mf_cnt})",
                promoted.len()
            );
            if wave == 3 {
                for (fi, ax) in promoted.iter().enumerate() {
                    println!(
                        "    Finalist #{}: {} | {} | {} | {} | {}:{}/{}:{}",
                        fi + 1,
                        ax.turn_order,
                        ax.hazards,
                        ax.void_rule,
                        ax.hazard_move,
                        ax.luck,
                        ax.sanctuary_slot,
                        ax.sanctuary_mode,
                        ax.command
                    );
                }
            }

            let boards: &[&str] = if wave == 2 {
                &["open"]
            } else {
                &["open", "pm9", "pm18", "pm0"]
            };
            for base_ax in promoted {
                for &bd in boards {
                    let mut ax = base_ax.clone();
                    ax.board = bd.into();
                    specs.push(make_spec(ax));
                }
            }
        }
        other => panic!("Unsupported v7 wave {other} (expected 10, 1, 2, or 3)"),
    }

    let total_runs = specs.len() * p_counts.len();
    println!(
        "=== v7 High-Precision Lab (Wave {wave}, {} configs / {total_runs} table runs, {games}g CRN/match, players={p_counts:?}) ===",
        specs.len()
    );

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create v7 out dir");
    }

    // Crash-safe resume: load any already-completed (id, players) rows from out_path!
    let mut rows: Vec<V7LabRow> = if out_path.exists() {
        std::fs::read_to_string(out_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<V7LabRow>>(&raw).ok())
            .unwrap_or_default()
    } else {
        Vec::with_capacity(total_runs)
    };
    let mut done_keys: std::collections::HashSet<(String, usize)> = rows
        .iter()
        .map(|r| (r.id.clone(), r.players))
        .collect();
    if !done_keys.is_empty() {
        println!("  Resuming Wave {wave}: skipping {} already-completed cells from {}", done_keys.len(), out_path.display());
    }
    for (ci, spec) in specs.iter().enumerate() {
        let mut ran_any = false;
        for &p in &p_counts {
            if done_keys.contains(&(spec.id.clone(), p)) {
                continue;
            }
            ran_any = true;
            let tgt = spec.targets_by_p[p];
            let row = evaluate_v7_config_cell(
                net,
                wave,
                &spec.id,
                &spec.label,
                &spec.axes,
                &spec.ruleset,
                p,
                tgt,
                games,
            );
            println!(
                "  [{:>3}/{}] {:<48} {}P T={:<2} | P:{:>4.1} [Sk:{:>2.0} Pc:{:>2.0} Ar:{:>2.0} Fr:{:>2.0}] {} | {:>4.1}t(p95:{:>2.0}) SD:{:>2.0}% | ΔE/C:{:+.2} | VLive:{:.1} DEd:{:.1} Loss:{:.0}%",
                ci + 1,
                specs.len(),
                &spec.id[..spec.id.len().min(48)],
                p,
                tgt,
                row.pareto_mean,
                row.pillar_skill,
                row.pillar_pacing,
                row.pillar_arc,
                row.pillar_fairness,
                if row.hard_gate_passed { "OK" } else { "NO" },
                row.avg_turns,
                row.p95_turns,
                (row.sd_rate + row.draw_rate) * 100.0,
                row.exp_minus_clb_rank,
                row.void_rate_when_goal_live,
                row.dead_end_dodge_rate,
                row.unclamped_punished_turn_rate * 100.0
            );
            done_keys.insert((spec.id.clone(), p));
            rows.push(row);
        }
        // Crash-safe incremental flush every 4 configs!
        if ran_any && ((ci + 1) % 4 == 0 || ci + 1 == specs.len()) {
            let json = serde_json::to_string_pretty(&rows).expect("serialize v7 lab json");
            std::fs::write(out_path, json).expect("write v7 lab json");
        }
    }
    println!("Saved v7 Lab JSON -> {}", out_path.display());
}

fn is_coherent_void(ax: &V7Axes) -> bool {
    !(ax.void_rule == "optional-swap"
        && (ax.hazards == "canonical" || ax.hazards == "mismatch-only"))
}

/// Promotes Open-Table configs to Wave 2 (`36`: `20 Choice + 8 Play-Move-Power + 8 Move-First`)
/// or Wave 3 (`8`: `4 Choice + 2 Play-Move-Power + 2 Move-First`), excluding empirically incoherent
/// `0-pt Void + Optional-Swap` configs. If a stratum has fewer eligible configs than its quota,
/// remaining slots spill over to the highest-ranked remaining eligible configs globally.
fn select_promoted_axes(prev_rows: &[V7LabRow], wave: u8) -> Vec<V7Axes> {
    let mut by_id: std::collections::BTreeMap<String, Vec<&V7LabRow>> =
        std::collections::BTreeMap::new();
    for r in prev_rows {
        if r.axes.board == "open" {
            by_id.entry(r.id.clone()).or_default().push(r);
        }
    }

    #[derive(Clone)]
    struct Candidate {
        id: String,
        eligible: bool,
        promo_score: f32,
        axes: V7Axes,
    }

    let mut all: Vec<Candidate> = by_id
        .into_iter()
        .filter(|(_, arr)| is_coherent_void(&arr[0].axes))
        .map(|(id, arr)| {
            let pass_cnt = arr.iter().filter(|r| r.hard_gate_passed).count();
            let catastrophic = arr
                .iter()
                .any(|r| (r.sd_rate + r.draw_rate) > 0.30 || r.max_power_fizzle_rate > 0.15);
            let eligible = if wave == 3 {
                pass_cnt == arr.len() && !catastrophic
            } else {
                // In Wave 1 -> Wave 2, tolerate at most 1 noisy tail-gate miss at small N
                pass_cnt + 1 >= arr.len() && !catastrophic
            };
            let mean_p = arr.iter().map(|r| r.pareto_mean).sum::<f32>() / (arr.len() as f32);
            let min_p = arr
                .iter()
                .map(|r| r.pareto_mean)
                .fold(f32::INFINITY, f32::min);
            let mean_sk = arr.iter().map(|r| r.pillar_skill).sum::<f32>() / (arr.len() as f32);
            let promo_score = if wave == 3 {
                0.75 * mean_p + 0.15 * min_p + 0.10 * mean_sk
                    - 0.15 * (arr[0].axes.rules_weight as f32)
            } else {
                0.70 * mean_p + 0.30 * min_p - 0.15 * (arr[0].axes.rules_weight as f32)
            };
            Candidate {
                id,
                eligible,
                promo_score,
                axes: arr[0].axes.clone(),
            }
        })
        .collect();

    all.sort_by(|a, b| {
        b.eligible
            .cmp(&a.eligible)
            .then(b.promo_score.total_cmp(&a.promo_score))
            .then(a.id.cmp(&b.id))
    });

    let quotas: &[(&str, usize)] = if wave == 2 {
        &[("choice", 20), ("play-move-power", 8), ("move-first", 8)]
    } else {
        &[("choice", 4), ("play-move-power", 2), ("move-first", 2)]
    };
    let keep_k: usize = quotas.iter().map(|(_, q)| *q).sum();

    let mut picked_ids = std::collections::HashSet::new();
    let mut picked_spatial = std::collections::HashSet::new();
    let mut selected: Vec<V7Axes> = Vec::with_capacity(keep_k);

    // 1) Fill each turn-order stratum quota from eligible coherent candidates.
    //    In Wave 3, deduplicate by core spatial mechanics `(turn_order, hazards, void_rule, hazard_move)`
    //    so power-package clones never consume finalist slots.
    for &(to, quota) in quotas {
        let mut taken = 0usize;
        for c in &all {
            if taken >= quota {
                break;
            }
            let spatial_key = (
                c.axes.turn_order.as_str(),
                c.axes.hazards.as_str(),
                c.axes.void_rule.as_str(),
                c.axes.hazard_move.as_str(),
            );
            if c.eligible
                && c.axes.turn_order == to
                && !picked_ids.contains(&c.id)
                && (wave != 3 || !picked_spatial.contains(&spatial_key))
            {
                picked_ids.insert(c.id.clone());
                picked_spatial.insert(spatial_key);
                selected.push(c.axes.clone());
                taken += 1;
            }
        }
    }

    // 2) Spill over any unfilled slots to the highest-ranked remaining coherent candidates globally.
    if selected.len() < keep_k {
        for c in &all {
            if selected.len() >= keep_k {
                break;
            }
            if !picked_ids.contains(&c.id) {
                picked_ids.insert(c.id.clone());
                selected.push(c.axes.clone());
            }
        }
    }

    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_first_5p_6p_targets_are_unclamped() {
        let all3 = schedule_targets("move-first", "all-three");
        let canon = schedule_targets("move-first", "canonical");
        let mis = schedule_targets("move-first", "mismatch-only");
        let phys = schedule_targets("move-first", "physical-only");
        // 5P: 7 / 8 / 9 / 10
        assert_eq!([all3[5], canon[5], mis[5], phys[5]], [7, 8, 9, 10]);
        // 6P: 8 / 8 / 9 / 10 (clears 4.8 rounds/player gate without clamping to 7)
        assert_eq!([all3[6], canon[6], mis[6], phys[6]], [8, 8, 9, 10]);
    }

    #[test]
    fn incoherent_zero_pt_void_optional_swap_is_excluded() {
        let make_ax = |hz: &str, vr: &str| V7Axes {
            board: "open".into(),
            turn_order: "choice".into(),
            hazards: hz.into(),
            void_rule: vr.into(),
            hazard_move: "stop".into(),
            luck: "replace-hand".into(),
            sanctuary_slot: "know-how".into(),
            sanctuary_mode: "self-and-perim".into(),
            command: "target5".into(),
            rules_weight: 2,
        };
        assert!(!is_coherent_void(&make_ax("canonical", "optional-swap")));
        assert!(!is_coherent_void(&make_ax("mismatch-only", "optional-swap")));
        assert!(is_coherent_void(&make_ax("all-three", "optional-swap")));
        assert!(is_coherent_void(&make_ax("physical-only", "optional-swap")));
        assert!(is_coherent_void(&make_ax("canonical", "auto-replace")));
        assert!(is_coherent_void(&make_ax("mismatch-only", "auto-replace")));
    }

    #[test]
    fn playmat_boards_share_identical_targets_with_open_table() {
        let base = V7Axes {
            board: "open".into(),
            turn_order: "choice".into(),
            hazards: "physical-only".into(),
            void_rule: "optional-swap".into(),
            hazard_move: "ricochet".into(),
            luck: "replace-hand".into(),
            sanctuary_slot: "know-how".into(),
            sanctuary_mode: "self-and-perim".into(),
            command: "target5".into(),
            rules_weight: 6,
        };
        let open_t = make_spec(base.clone()).targets_by_p;
        for bd in ["pm9", "pm18", "pm0"] {
            let mut ax = base.clone();
            ax.board = bd.into();
            assert_eq!(make_spec(ax).targets_by_p, open_t, "board {bd} must match Open Table targets");
        }
    }
}
