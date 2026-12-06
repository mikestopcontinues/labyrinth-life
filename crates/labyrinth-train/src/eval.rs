use crate::model::FastNet;
use crate::selfplay::build_subset_deck;
use labyrinth_ai::encoder::{encode_actions, encode_state, get_candidate_actions};
use labyrinth_ai::heuristic::{choose_ai_action, AiDifficulty};
use labyrinth_ai::mcts::{run_mcts_with_session, AlphaZeroTier, MctsConfig, MctsSession};
use labyrinth_deck::hash_seed;
use labyrinth_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use labyrinth_rules::types::{
    BoardModifyScope, CommandMode, ConnectivityMode, DeckExhaustionMode, DevianceMode, GamePhase,
    HazardMoveMode, KnowHowMode, LuckMode, PlacementOverflowMode, PlaymatRimMode, Power,
    RulesetConfig, TurnOrderMode, VoidBehavior,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Clone, Copy)]
pub enum SeatAgent<'a> {
    Heuristic(AiDifficulty),
    AlphaZero { net: &'a FastNet, cfg: MctsConfig },
}

impl<'a> SeatAgent<'a> {
    pub fn az_eval(net: &'a FastNet, sims: usize, determinizations: usize) -> Self {
        Self::AlphaZero {
            net,
            cfg: MctsConfig {
                simulations: sims,
                determinizations: determinizations.max(1),
                c_puct: 1.4,
                fpu_reduction: 0.24,
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.0,
                use_gumbel: false,
                gumbel_top_k: 16,
                gumbel_noise: false,
                prune_policy_target: false,
            },
        }
    }

    pub fn az_tier(net: &'a FastNet, tier: AlphaZeroTier) -> Self {
        Self::AlphaZero {
            net,
            cfg: tier.mcts_config(),
        }
    }
}

pub struct ArenaMatchResult {
    pub win_rates: Vec<f32>,
    pub avg_turns: f32,
    pub sd_rate: f32,
    pub draw_rate: f32,
    pub avg_spread: f32,
    pub avg_dead_ends: f32,
    pub avg_voids: f32,
    pub avg_sabotage: f32,
    pub avg_lead_changes: f32,
    pub avg_policy_entropy: f32,
    pub avg_sanctuary_self: f32,
    pub avg_sanctuary_perimeter: f32,
    pub avg_void_swaps: f32,
    pub avg_void_keeps: f32,
    pub power_usage_totals: [u64; 16],
}

/// Plays `games` seat-rotated matches in parallel across all CPU cores (optionally on a custom power subset).
pub fn run_arena_match(
    label: &str,
    agents: &[SeatAgent<'_>],
    target_points: i16,
    ruleset: &RulesetConfig,
    power_subset: Option<&[Power]>,
    games: usize,
) -> ArenaMatchResult {
    let n = agents.len();
    let results: Vec<(
        Vec<f32>,
        u32,
        bool,
        bool,
        f32,
        u32,
        u32,
        u32,
        u32,
        f32,
        [u32; 16],
        u32,
        u32,
        u32,
        u32,
    )> = (0..games)
        .into_par_iter()
        .map(|g| {
            let seed = format!("arena-{label}-{n}p-T{target_points}-{g}");
            let prebuilt = power_subset.map(|sub| build_subset_deck(&seed, sub));
            let mut state = create_game(&seed, n, target_points, ruleset.clone(), prebuilt);
            let mut rng = hash_seed(&format!("play:{seed}"));
            let rot = g % n;
            let mut sessions: Vec<MctsSession> = (0..n).map(|_| MctsSession::new()).collect();

            let mut steps = 0usize;
            let mut lead_changes = 0u32;
            let mut last_sole_leader: Option<usize> = None;
            let mut entropy_sum = 0.0f32;
            let mut entropy_cnt = 0u32;

            while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 3500 {
                let actor = get_acting_player_index(&state).unwrap() as usize;
                let orig_agent_idx = (actor + rot) % n;
                let action = match agents[orig_agent_idx] {
                    SeatAgent::Heuristic(diff) => choose_ai_action(&state, diff, &mut rng),
                    SeatAgent::AlphaZero { net, cfg } => {
                        let sr = run_mcts_with_session(
                            &state,
                            net,
                            &cfg,
                            &mut rng,
                            Some(&mut sessions[actor]),
                        );
                        if sr.visit_policy.len() >= 2 {
                            let h: f32 = sr
                                .visit_policy
                                .iter()
                                .filter(|&&p| p > 1e-6)
                                .map(|&p| -p * p.ln())
                                .sum();
                            entropy_sum += h / (sr.visit_policy.len() as f32).ln().max(1e-6);
                            entropy_cnt += 1;
                        }
                        sr.chosen_action
                    }
                };
                let prev_snap = state.clone();
                apply_action_mut(&mut state, action).expect("arena action legal");
                sessions[actor].advance_after_action(&prev_snap, action, &state);
                for (si, sess) in sessions.iter_mut().enumerate() {
                    if si != actor {
                        sess.clear();
                    }
                }

                // Track sole-leader changes for comeback tension telemetry
                let max_sc = state.players.iter().map(|p| p.score).max().unwrap_or(0);
                if max_sc > 0 {
                    let leaders: Vec<usize> = state
                        .players
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.score == max_sc)
                        .map(|(i, _)| i)
                        .collect();
                    if leaders.len() == 1 {
                        let sole = Some(leaders[0]);
                        if last_sole_leader.is_some() && last_sole_leader != sole {
                            lead_changes += 1;
                        }
                        last_sole_leader = sole;
                    }
                }
                steps += 1;
            }

            let mut wins = vec![0.0f32; n];
            let mut is_draw = true;
            if let GamePhase::GameOver { winner_ids, .. } = &state.phase {
                if !winner_ids.is_empty() {
                    is_draw = false;
                    let share = 1.0 / (winner_ids.len() as f32);
                    for &wid in winner_ids {
                        let orig = (wid as usize + rot) % n;
                        wins[orig] += share;
                    }
                }
            }
            let max_s = state.players.iter().map(|p| p.score).max().unwrap_or(0);
            let min_s = state.players.iter().map(|p| p.score).min().unwrap_or(0);
            let avg_ent = if entropy_cnt > 0 {
                entropy_sum / (entropy_cnt as f32)
            } else {
                0.0
            };
            (
                wins,
                state.turn,
                state.telemetry.sudden_death_triggered,
                is_draw,
                (max_s - min_s) as f32,
                state.telemetry.dead_ends,
                state.telemetry.voids,
                state.telemetry.sabotage_powers,
                lead_changes,
                avg_ent,
                state.telemetry.power_usage,
                state.telemetry.sanctuary_self_uses,
                state.telemetry.sanctuary_perimeter_uses,
                state.telemetry.void_goal_swaps,
                state.telemetry.void_goal_keeps,
            )
        })
        .collect();

    let mut total_wins = vec![0.0f32; n];
    let mut turn_sum = 0.0f32;
    let mut sd_sum = 0.0f32;
    let mut draw_sum = 0.0f32;
    let mut spread_sum = 0.0f32;
    let mut de_sum = 0.0f32;
    let mut void_sum = 0.0f32;
    let mut sab_sum = 0.0f32;
    let mut lc_sum = 0.0f32;
    let mut ent_sum = 0.0f32;
    let mut sanc_self_sum = 0.0f32;
    let mut sanc_perim_sum = 0.0f32;
    let mut void_swap_sum = 0.0f32;
    let mut void_keep_sum = 0.0f32;
    let mut pwr_totals = [0u64; 16];

    for (w, t, sd, dr, sp, de, v, sab, lc, ent, pwr, ss, spm, vs, vk) in results {
        for i in 0..n {
            total_wins[i] += w[i];
        }
        turn_sum += t as f32;
        if sd {
            sd_sum += 1.0;
        }
        if dr {
            draw_sum += 1.0;
        }
        spread_sum += sp;
        de_sum += de as f32;
        void_sum += v as f32;
        sab_sum += sab as f32;
        lc_sum += lc as f32;
        ent_sum += ent;
        sanc_self_sum += ss as f32;
        sanc_perim_sum += spm as f32;
        void_swap_sum += vs as f32;
        void_keep_sum += vk as f32;
        for i in 0..16 {
            pwr_totals[i] += pwr[i] as u64;
        }
    }

    let denom = games.max(1) as f32;
    ArenaMatchResult {
        win_rates: total_wins.into_iter().map(|w| w / denom).collect(),
        avg_turns: turn_sum / denom,
        sd_rate: sd_sum / denom,
        draw_rate: draw_sum / denom,
        avg_spread: spread_sum / denom,
        avg_dead_ends: de_sum / denom,
        avg_voids: void_sum / denom,
        avg_sabotage: sab_sum / denom,
        avg_lead_changes: lc_sum / denom,
        avg_policy_entropy: ent_sum / denom,
        avg_sanctuary_self: sanc_self_sum / denom,
        avg_sanctuary_perimeter: sanc_perim_sum / denom,
        avg_void_swaps: void_swap_sum / denom,
        avg_void_keeps: void_keep_sum / denom,
        power_usage_totals: pwr_totals,
    }
}

/// Converts a 2-player win rate `p` into a logistic Elo delta relative to an opponent.
#[inline]
pub fn win_rate_to_elo_delta(p: f32) -> f32 {
    let clamped = p.clamp(0.015, 0.985);
    400.0 * (clamped / (1.0 - clamped)).log10()
}

/// Converts an N-player win rate (1 agent vs N-1 identical opponents) into an equivalent 2P Elo delta
/// via Bradley-Terry odds `p / ((1 - p) / (N - 1))`.
#[inline]
pub fn multiplayer_win_rate_to_elo_delta(p: f32, n: usize) -> f32 {
    let clamped = p.clamp(0.015, 0.985);
    let opp_count = (n.saturating_sub(1)).max(1) as f32;
    let odds = (clamped * opp_count) / (1.0 - clamped);
    400.0 * odds.log10()
}

/// Held-out OOD 12-power subset A: drops Gusto, Command, Deviance, Brawn.
pub fn ood_power_subset_a() -> Vec<Power> {
    Power::ALL
        .iter()
        .copied()
        .filter(|p| !matches!(p, Power::Gusto | Power::Command | Power::Deviance | Power::Brawn))
        .collect()
}

/// Held-out OOD 12-power subset B: drops Faith, Wit, Lust, Greed (zero chaining / zero bonus turns).
pub fn ood_power_subset_b() -> Vec<Power> {
    Power::ALL
        .iter()
        .copied()
        .filter(|p| !matches!(p, Power::Faith | Power::Wit | Power::Lust | Power::Greed))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundEvalReport {
    pub canon_2p_vs_easy: f32,
    pub canon_2p_vs_med: f32,
    pub canon_2p_vs_hard: f32,
    pub canon_4p_vs_med: f32,
    pub canon_4p_vs_hard: f32,
    #[serde(default)]
    pub canon_5p_vs_hard: f32,
    pub vs_prev_best_2p: Option<f32>,
    pub ood_sub_a_2p_vs_hard: f32,
    pub ood_sub_b_2p_vs_hard: f32,
    pub ood_playmat_3p_vs_hard: f32,
    pub ood_sd_4p_vs_med: f32,
    pub ood_skyscraper_3p_vs_med: f32,
    #[serde(default)]
    pub ood_choice_adj_2p_vs_hard: f32,
    #[serde(default)]
    pub ood_avatar_3p_vs_hard: f32,
    /// Anchored Elo (`Stage-1 Medium = 1500`, `Hard ≈ 1680`) on Canonical Flat-7 suite.
    pub canon_elo: f32,
    /// Anchored Elo across the held-out OOD Robustness suite (power subsets + rule variants).
    pub ood_elo: f32,
    /// Weighted combined Elo (55% Canonical + 45% OOD) used for best-checkpoint gating & plateau detection.
    pub combined_elo: f32,
}

const ANCHOR_EASY_ELO: f32 = 1220.0;
const ANCHOR_MED_ELO: f32 = 1500.0;
const ANCHOR_HARD_ELO: f32 = 1680.0;

pub fn evaluate_round_suite(
    net: &FastNet,
    prev_best: Option<&FastNet>,
    sims: usize,
    games_per_match: usize,
) -> RoundEvalReport {
    let az = SeatAgent::az_eval(net, sims, if sims >= 64 { 2 } else { 1 });
    let easy = SeatAgent::Heuristic(AiDifficulty::Easy);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);

    let canon = RulesetConfig::canonical();
    let playmat = RulesetConfig::infinite_playmat();
    let mut sd_only = RulesetConfig::canonical();
    sd_only.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
    let mut skyscraper = RulesetConfig::canonical();
    skyscraper.board_radius_limit = Some(3);
    skyscraper.placement_overflow_mode = PlacementOverflowMode::Stack;
    skyscraper.connectivity_mode = ConnectivityMode::AllCards;

    let mut choice_adj = RulesetConfig::canonical();
    choice_adj.turn_order_mode = TurnOrderMode::ChoicePerTurn;
    choice_adj.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;

    let mut avatar_mode = RulesetConfig::canonical();
    avatar_mode.avatar_single_power_goal = true;
    avatar_mode.avatar_ability_charges = 1;
    avatar_mode.sabotage_cooldown_turns = 1;

    let sub_a = ood_power_subset_a();
    let sub_b = ood_power_subset_b();

    // Canonical suite (2P..5P)
    let r_2e = run_arena_match("eval-2e", &[az, easy], 7, &canon, None, games_per_match);
    let r_2m = run_arena_match("eval-2m", &[az, med], 7, &canon, None, games_per_match);
    let r_2h = run_arena_match("eval-2h", &[az, hard], 7, &canon, None, games_per_match);
    let r_4m = run_arena_match(
        "eval-4m",
        &[az, med, med, med],
        7,
        &canon,
        None,
        games_per_match,
    );
    let r_4h = run_arena_match(
        "eval-4h",
        &[az, hard, hard, hard],
        7,
        &canon,
        None,
        games_per_match,
    );
    let r_5h = run_arena_match(
        "eval-5h",
        &[az, hard, hard, hard, hard],
        7,
        &canon,
        None,
        (games_per_match * 2 / 3).max(12),
    );

    let vs_prev_best_2p = prev_best.map(|pb| {
        let pb_agent = SeatAgent::az_eval(pb, sims, if sims >= 64 { 2 } else { 1 });
        run_arena_match("eval-prev", &[az, pb_agent], 7, &canon, None, games_per_match).win_rates[0]
    });

    // Held-out OOD Robustness suite (subsets + classic variants + new v4 mechanics!)
    let ood_games = (games_per_match * 3 / 4).max(12);
    let r_suba = run_arena_match("ood-suba", &[az, hard], 7, &canon, Some(&sub_a), ood_games);
    let r_subb = run_arena_match("ood-subb", &[az, hard], 7, &canon, Some(&sub_b), ood_games);
    let r_pm = run_arena_match("ood-pm3", &[az, hard, hard], 7, &playmat, None, ood_games);
    let r_sd = run_arena_match("ood-sd4", &[az, med, med, med], 7, &sd_only, None, ood_games);
    let r_sky = run_arena_match("ood-sky3", &[az, med, med], 7, &skyscraper, None, ood_games);
    let r_ca = run_arena_match("ood-ca2", &[az, hard], 7, &choice_adj, None, ood_games);
    let r_av = run_arena_match("ood-av3", &[az, hard, hard], 7, &avatar_mode, None, ood_games);

    // Anchored Elo calculation
    let elo_2e = ANCHOR_EASY_ELO + win_rate_to_elo_delta(r_2e.win_rates[0]);
    let elo_2m = ANCHOR_MED_ELO + win_rate_to_elo_delta(r_2m.win_rates[0]);
    let elo_2h = ANCHOR_HARD_ELO + win_rate_to_elo_delta(r_2h.win_rates[0]);
    let elo_4m = ANCHOR_MED_ELO + multiplayer_win_rate_to_elo_delta(r_4m.win_rates[0], 4);
    let elo_4h = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(r_4h.win_rates[0], 4);
    let elo_5h = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(r_5h.win_rates[0], 5);
    let canon_elo = 0.08 * elo_2e
        + 0.20 * elo_2m
        + 0.27 * elo_2h
        + 0.13 * elo_4m
        + 0.17 * elo_4h
        + 0.15 * elo_5h;

    let elo_suba = ANCHOR_HARD_ELO + win_rate_to_elo_delta(r_suba.win_rates[0]);
    let elo_subb = ANCHOR_HARD_ELO + win_rate_to_elo_delta(r_subb.win_rates[0]);
    let elo_pm = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(r_pm.win_rates[0], 3);
    let elo_sd = ANCHOR_MED_ELO + multiplayer_win_rate_to_elo_delta(r_sd.win_rates[0], 4);
    let elo_sky = ANCHOR_MED_ELO + multiplayer_win_rate_to_elo_delta(r_sky.win_rates[0], 3);
    let elo_ca = ANCHOR_HARD_ELO + win_rate_to_elo_delta(r_ca.win_rates[0]);
    let elo_av = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(r_av.win_rates[0], 3);
    let ood_elo = 0.18 * elo_suba
        + 0.18 * elo_subb
        + 0.14 * elo_pm
        + 0.10 * elo_sd
        + 0.10 * elo_sky
        + 0.15 * elo_ca
        + 0.15 * elo_av;

    let combined_elo = 0.55 * canon_elo + 0.45 * ood_elo;

    RoundEvalReport {
        canon_2p_vs_easy: r_2e.win_rates[0],
        canon_2p_vs_med: r_2m.win_rates[0],
        canon_2p_vs_hard: r_2h.win_rates[0],
        canon_4p_vs_med: r_4m.win_rates[0],
        canon_4p_vs_hard: r_4h.win_rates[0],
        canon_5p_vs_hard: r_5h.win_rates[0],
        vs_prev_best_2p,
        ood_sub_a_2p_vs_hard: r_suba.win_rates[0],
        ood_sub_b_2p_vs_hard: r_subb.win_rates[0],
        ood_playmat_3p_vs_hard: r_pm.win_rates[0],
        ood_sd_4p_vs_med: r_sd.win_rates[0],
        ood_skyscraper_3p_vs_med: r_sky.win_rates[0],
        ood_choice_adj_2p_vs_hard: r_ca.win_rates[0],
        ood_avatar_3p_vs_hard: r_av.win_rates[0],
        canon_elo,
        ood_elo,
        combined_elo,
    }
}

pub fn run_tier_calibration(net: &FastNet, games: usize) {
    let canon = RulesetConfig::canonical();
    let easy = SeatAgent::Heuristic(AiDifficulty::Easy);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);

    println!("\n=== AlphaZero Difficulty Tier Calibration ({games}g/match, Canonical Flat-7) ===");
    println!(
        "{:<12} | {:>5} | {:>4} | {:>8} | {:>8} | {:>8} | {:>7}",
        "Tier", "Sims", "Temp", "vs Easy", "vs Med", "vs Hard", "Est Elo"
    );
    println!("{}", "-".repeat(72));

    for tier in AlphaZeroTier::ALL {
        let cfg = tier.mcts_config();
        let agent = SeatAgent::az_tier(net, tier);
        let re = run_arena_match(&format!("cal-e-{}", tier.label()), &[agent, easy], 7, &canon, None, games);
        let rm = run_arena_match(&format!("cal-m-{}", tier.label()), &[agent, med], 7, &canon, None, games);
        let rh = run_arena_match(&format!("cal-h-{}", tier.label()), &[agent, hard], 7, &canon, None, games);
        let est_elo = 0.25 * (ANCHOR_EASY_ELO + win_rate_to_elo_delta(re.win_rates[0]))
            + 0.40 * (ANCHOR_MED_ELO + win_rate_to_elo_delta(rm.win_rates[0]))
            + 0.35 * (ANCHOR_HARD_ELO + win_rate_to_elo_delta(rh.win_rates[0]));
        println!(
            "{:<12} | {:>2}x{:<2} | {:>4.2} | {:>7.1}% | {:>7.1}% | {:>7.1}% | {:>7.0}",
            tier.label(),
            cfg.simulations,
            cfg.determinizations,
            cfg.temperature,
            re.win_rates[0] * 100.0,
            rm.win_rates[0] * 100.0,
            rh.win_rates[0] * 100.0,
            est_elo,
        );
    }
}

pub fn run_balance_sweep(net: &FastNet, sims: usize, games_per_cell: usize) {
    let modes: Vec<(&str, RulesetConfig)> = vec![
        ("canonical", RulesetConfig::canonical()),
        ("infinite-playmat", RulesetConfig::infinite_playmat()),
        ("sudden-death-only", {
            let mut r = RulesetConfig::canonical();
            r.deck_exhaustion_mode = DeckExhaustionMode::SuddenDeathOnly;
            r
        }),
    ];

    println!(
        "\n=== Stage 3 AlphaZero Balance Telemetry ({sims} MCTS sims, {games_per_cell} games/cell) ==="
    );

    for (mode_name, ruleset) in &modes {
        println!("\n-- Mode: {mode_name} --");
        for target in [7i16, 8, 9, 11] {
            if *mode_name == "sudden-death-only" && target > 8 {
                continue;
            }
            if *mode_name == "infinite-playmat" && target > 8 {
                continue;
            }
            println!("  [Target = {target}]");
            for p in 2..=6 {
                let agents = vec![SeatAgent::az_eval(net, sims, 1); p];
                let res = run_arena_match(
                    &format!("sw-{mode_name}"),
                    &agents,
                    target,
                    ruleset,
                    None,
                    games_per_cell,
                );
                let tp = res.avg_turns / (p as f32);
                println!(
                    "    {p}P | total {:>5.1}t ({:>4.1}/p) | SD {:>3.0}% | spread {:>4.1} | deadEnd {:>4.1} | void {:>3.1} | sabPwr {:>4.1}",
                    res.avg_turns,
                    tp,
                    res.sd_rate * 100.0,
                    res.avg_spread,
                    res.avg_dead_ends,
                    res.avg_voids,
                    res.avg_sabotage,
                );
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchScalePoint {
    pub label: String,
    pub total_sims: usize,
    pub vs_easy: f32,
    pub vs_med: f32,
    pub vs_hard: f32,
    pub elo: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HorizonPoint {
    pub target_points: i16,
    pub matchup: String,
    pub win_rate: f32,
    pub avg_turns: f32,
    pub elo_delta: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerCountPoint {
    pub player_count: usize,
    pub matchup: String,
    pub strong_win_rate: f32,
    pub fair_share: f32,
    pub lift_ratio: f32,
    pub implied_elo_delta: f32,
    pub avg_turns: f32,
    pub avg_sabotage: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MixedTableResult {
    pub label: String,
    pub seats: Vec<String>,
    pub win_rates: Vec<f32>,
    pub avg_turns: f32,
    pub avg_sabotage: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairwiseMatrix {
    pub labels: Vec<String>,
    /// Row i vs Col j: win rate of Row i in 2P Canonical Flat-7.
    pub win_rates: Vec<Vec<f32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityStudyReport {
    pub games_per_match: usize,
    pub search_scaling: Vec<SearchScalePoint>,
    pub horizon_scaling: Vec<HorizonPoint>,
    pub player_count_compression: Vec<PlayerCountPoint>,
    pub mixed_tables: Vec<MixedTableResult>,
    pub pairwise_2p: PairwiseMatrix,
}

/// Runs a comprehensive empirical study disentangling game-intrinsic skill normalization
/// (horizon luck, multiplayer bash-the-leader, player count) from search/network ceilings.
pub fn run_capability_study(net: &FastNet, games: usize, out_path: &std::path::Path) {
    let canon = RulesetConfig::canonical();
    let easy = SeatAgent::Heuristic(AiDifficulty::Easy);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);
    let az_nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let az_cas = SeatAgent::az_tier(net, AlphaZeroTier::Casual);
    let az_clb = SeatAgent::az_tier(net, AlphaZeroTier::Club);
    let az_exp = SeatAgent::az_tier(net, AlphaZeroTier::Expert);

    println!("=== Running Capability & Skill-Normalization Study ({games}g/match) ===");

    // 1. Search-budget scaling (0 -> 768 total sims)
    println!("[1/5] Search-budget scaling (0..768 sims)...");
    let mk_cfg = |simulations: usize, determinizations: usize, temperature: f32| MctsConfig {
        simulations,
        determinizations,
        c_puct: 1.4,
        fpu_reduction: 0.24,
        dirichlet_alpha: 0.35,
        dirichlet_eps: 0.0,
        temperature,
        use_gumbel: false,
        gumbel_top_k: 16,
        gumbel_noise: false,
        prune_policy_target: false,
    };
    let budgets: Vec<(&str, MctsConfig)> = vec![
        ("0 (Policy T=1.0)", mk_cfg(0, 1, 1.0)),
        ("0 (Policy Greedy)", mk_cfg(0, 1, 0.0)),
        ("12x1 (12)", mk_cfg(12, 1, 0.0)),
        ("48x1 (48)", mk_cfg(48, 1, 0.0)),
        ("96x2 (192)", mk_cfg(96, 2, 0.0)),
        ("240x2 (480)", mk_cfg(240, 2, 0.0)),
        ("384x2 (768)", mk_cfg(384, 2, 0.0)),
    ];
    let mut search_scaling = Vec::new();
    for (lbl, cfg) in budgets {
        let a = SeatAgent::AlphaZero { net, cfg };
        let re = run_arena_match(&format!("sc-e-{lbl}"), &[a, easy], 7, &canon, None, games);
        let rm = run_arena_match(&format!("sc-m-{lbl}"), &[a, med], 7, &canon, None, games);
        let rh = run_arena_match(&format!("sc-h-{lbl}"), &[a, hard], 7, &canon, None, games);
        let elo = 0.25 * (ANCHOR_EASY_ELO + win_rate_to_elo_delta(re.win_rates[0]))
            + 0.40 * (ANCHOR_MED_ELO + win_rate_to_elo_delta(rm.win_rates[0]))
            + 0.35 * (ANCHOR_HARD_ELO + win_rate_to_elo_delta(rh.win_rates[0]));
        println!("  {:<18} | E:{:>5.1}% M:{:>5.1}% H:{:>5.1}% | Elo {:>4.0}", lbl, re.win_rates[0]*100.0, rm.win_rates[0]*100.0, rh.win_rates[0]*100.0, elo);
        search_scaling.push(SearchScalePoint {
            label: lbl.to_string(),
            total_sims: cfg.simulations * cfg.determinizations,
            vs_easy: re.win_rates[0],
            vs_med: rm.win_rates[0],
            vs_hard: rh.win_rates[0],
            elo,
        });
    }

    // 2. Horizon / Game-length scaling (Target 7 vs 11 vs 15, 2P)
    println!("[2/5] Horizon scaling (Target = 7, 11, 15)...");
    let mut horizon_scaling = Vec::new();
    let horizon_pairs: Vec<(&str, SeatAgent<'_>, SeatAgent<'_>)> = vec![
        ("AZ-Expert vs Easy", az_exp, easy),
        ("AZ-Expert vs Medium", az_exp, med),
        ("AZ-Expert vs Hard", az_exp, hard),
        ("Hard vs Easy", hard, easy),
        ("Hard vs Medium", hard, med),
        ("Medium vs Easy", med, easy),
    ];
    for target in [7i16, 11, 15] {
        for (name, a, b) in &horizon_pairs {
            let res = run_arena_match(&format!("hor-{name}-T{target}"), &[*a, *b], target, &canon, None, games);
            horizon_scaling.push(HorizonPoint {
                target_points: target,
                matchup: (*name).to_string(),
                win_rate: res.win_rates[0],
                avg_turns: res.avg_turns,
                elo_delta: win_rate_to_elo_delta(res.win_rates[0]),
            });
        }
    }

    // 3. Player-count skill compression (2P..6P, Flat-7): 1 Strong vs (N-1) Weak
    println!("[3/5] Player-count skill compression (2P..6P)...");
    let mut player_count_compression = Vec::new();
    let pc_matchups: Vec<(&str, SeatAgent<'_>, SeatAgent<'_>)> = vec![
        ("1x AZ-Expert vs Easy", az_exp, easy),
        ("1x AZ-Expert vs Medium", az_exp, med),
        ("1x AZ-Expert vs Hard", az_exp, hard),
        ("1x Hard vs Easy", hard, easy),
        ("1x Hard vs Medium", hard, med),
        ("1x Medium vs Easy", med, easy),
    ];
    for p in 2..=6 {
        for (name, strong, weak) in &pc_matchups {
            let mut agents = Vec::with_capacity(p);
            agents.push(*strong);
            for _ in 1..p {
                agents.push(*weak);
            }
            let res = run_arena_match(&format!("pc-{name}-{p}p"), &agents, 7, &canon, None, games);
            let fair = 1.0 / (p as f32);
            let wr = res.win_rates[0];
            player_count_compression.push(PlayerCountPoint {
                player_count: p,
                matchup: (*name).to_string(),
                strong_win_rate: wr,
                fair_share: fair,
                lift_ratio: wr / fair,
                implied_elo_delta: multiplayer_win_rate_to_elo_delta(wr, p),
                avg_turns: res.avg_turns,
                avg_sabotage: res.avg_sabotage,
            });
        }
    }

    // 4. Mixed-capability tables (seat-rotated)
    println!("[4/5] Mixed-capability tables...");
    let mixed_specs: Vec<(&str, Vec<(&str, SeatAgent<'_>)>)> = vec![
        ("4P Full Spectrum", vec![("Easy", easy), ("Medium", med), ("Hard", hard), ("AZ-Expert", az_exp)]),
        ("4P AlphaZero Ladder", vec![("AZ-Novice", az_nov), ("AZ-Casual", az_cas), ("AZ-Club", az_clb), ("AZ-Expert", az_exp)]),
        ("5P All Capabilities", vec![("Easy", easy), ("AZ-Casual", az_cas), ("Medium", med), ("Hard", hard), ("AZ-Expert", az_exp)]),
        ("4P 2x Strong vs 2x Med", vec![("AZ-Expert", az_exp), ("Hard", hard), ("Medium A", med), ("Medium B", med)]),
        ("6P Mixed Table", vec![("Easy", easy), ("AZ-Novice", az_nov), ("Medium", med), ("AZ-Club", az_clb), ("Hard", hard), ("AZ-Expert", az_exp)]),
    ];
    let mut mixed_tables = Vec::new();
    let mix_games = (games * 3 / 2).max(36);
    for (label, seats) in mixed_specs {
        let names: Vec<String> = seats.iter().map(|(s, _)| (*s).to_string()).collect();
        let agents: Vec<SeatAgent<'_>> = seats.iter().map(|(_, a)| *a).collect();
        let res = run_arena_match(&format!("mix-{label}"), &agents, 7, &canon, None, mix_games);
        println!("  {:<24} | {:?}", label, names.iter().zip(res.win_rates.iter()).map(|(n, w)| format!("{n}:{:.0}%", w*100.0)).collect::<Vec<_>>());
        mixed_tables.push(MixedTableResult {
            label: label.to_string(),
            seats: names,
            win_rates: res.win_rates,
            avg_turns: res.avg_turns,
            avg_sabotage: res.avg_sabotage,
        });
    }

    // 5. Full 2P pairwise matrix (7x7)
    println!("[5/5] 2P pairwise round-robin matrix (7x7)...");
    let roster: Vec<(&str, SeatAgent<'_>)> = vec![
        ("Easy", easy),
        ("AZ-Novice", az_nov),
        ("AZ-Casual", az_cas),
        ("Medium", med),
        ("AZ-Club", az_clb),
        ("Hard", hard),
        ("AZ-Expert", az_exp),
    ];
    let k = roster.len();
    let mut mat = vec![vec![0.5f32; k]; k];
    for i in 0..k {
        for j in (i + 1)..k {
            let res = run_arena_match(
                &format!("rr-{}-vs-{}", roster[i].0, roster[j].0),
                &[roster[i].1, roster[j].1],
                7,
                &canon,
                None,
                games,
            );
            mat[i][j] = res.win_rates[0];
            mat[j][i] = res.win_rates[1];
        }
    }

    let report = CapabilityStudyReport {
        games_per_match: games,
        search_scaling,
        horizon_scaling,
        player_count_compression,
        mixed_tables,
        pairwise_2p: PairwiseMatrix {
            labels: roster.into_iter().map(|(s, _)| s.to_string()).collect(),
            win_rates: mat,
        },
    };

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create study out parent");
    }
    std::fs::write(out_path, serde_json::to_string_pretty(&report).unwrap())
        .expect("write capability study json");
    println!("Saved capability study JSON -> {}", out_path.display());
}

/// Micro-profiles every component of MCTS (`get_candidate_actions`, `encode_state`,
/// `encode_actions`, `FastNet::evaluate_with_logits`, and full `run_mcts` at 64/256 sims)
/// on realistic mid-game 2P & 4P states so we can optimize throughput empirically before training!
pub fn run_perf_bench(net: &FastNet) {
    println!("=== Labyrinth-AZ v4 Micro-Profiler & Throughput Benchmark ===");
    for n in [2usize, 4, 6] {
        let mut state = create_game(&format!("bench-{n}p"), n, 7, RulesetConfig::canonical(), None);
        let mut rng = 0xCAFE_BABEu32;
        // Advance ~35 actions into a rich mid-game PlayCard state
        for _ in 0..80 {
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                break;
            }
            if matches!(state.phase, GamePhase::PlayCard { .. }) && state.board.len() >= 10 {
                break;
            }
            let act = choose_ai_action(&state, AiDifficulty::Medium, &mut rng);
            apply_action_mut(&mut state, act).unwrap();
        }

        let iters = 100usize;
        let t0 = Instant::now();
        let mut cand = Vec::new();
        for _ in 0..iters {
            cand = get_candidate_actions(&state, &mut rng);
        }
        let cand_us = t0.elapsed().as_micros() as f64 / iters as f64;

        let t1 = Instant::now();
        let mut sf = [0.0f32; labyrinth_ai::encoder::STATE_DIM];
        for _ in 0..iters {
            sf = encode_state(&state);
        }
        let state_us = t1.elapsed().as_micros() as f64 / iters as f64;

        let t2 = Instant::now();
        let mut af = Vec::new();
        for _ in 0..iters {
            af = encode_actions(&state, &cand);
        }
        let act_us = t2.elapsed().as_micros() as f64 / iters as f64;

        let t3 = Instant::now();
        for _ in 0..iters {
            let _ = net.evaluate_with_logits(&sf, &af, n);
        }
        let net_us = t3.elapsed().as_micros() as f64 / iters as f64;

        let batch_sf = [sf; 8];
        let batch_af = [af.as_slice(); 8];
        let t3b = Instant::now();
        for _ in 0..(iters / 4).max(1) {
            let _ = net.evaluate_batch(&batch_sf, &batch_af, n);
        }
        let batch8_us_per_leaf =
            t3b.elapsed().as_micros() as f64 / (((iters / 4).max(1) * 8) as f64);

        let t4 = Instant::now();
        let cfg = MctsConfig {
            simulations: 64,
            determinizations: 1,
            c_puct: 1.45,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.0,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
        };
        let _ = run_mcts_with_session(&state, net, &cfg, &mut rng, None);
        let mcts64_ms = t4.elapsed().as_secs_f64() * 1000.0;

        println!(
            "  {n}P (board={}, K={:>2}) | cand {:>5.1}us | enc_st {:>5.1}us | enc_act {:>6.1}us | FastNet 1x {:>6.1}us | Batch8 {:>6.1}us/leaf ({:.2}x) | 64-sim MCTS {:>5.1}ms",
            state.board.len(),
            cand.len(),
            cand_us,
            state_us,
            act_us,
            net_us,
            batch8_us_per_leaf,
            net_us / batch8_us_per_leaf.max(1e-6),
            mcts64_ms
        );
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VariantFunRow {
    pub variant_id: String,
    pub label: String,
    pub player_count: usize,
    pub skill_gap_strong_vs_club: f32,
    pub skill_gap_club_vs_novice: f32,
    pub avg_turns: f32,
    pub avg_lead_changes: f32,
    pub avg_spread: f32,
    pub avg_policy_entropy: f32,
    pub avg_sabotage: f32,
    pub sd_rate: f32,
    pub power_entropy: f32,
}

/// Strategy & Fun Variant Comparison Harness: compares Canonical vs Mike's new game-design
/// variants across Skill Expressiveness, Comeback Tension, Decision Richness, and Pacing!
pub fn run_variant_fun_harness(net: &FastNet, games: usize, out_path: &std::path::Path) {
    let nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let clb = SeatAgent::az_tier(net, AlphaZeroTier::Club);
    let exp = SeatAgent::az_tier(net, AlphaZeroTier::Expert);

    let low_sab_subset: Vec<Power> = Power::ALL
        .iter()
        .copied()
        .filter(|p| !matches!(p, Power::Charm | Power::Command | Power::KnowHow | Power::Deviance))
        .collect();

    let variants: Vec<(&str, &str, i16, RulesetConfig, Option<Vec<Power>>)> = vec![
        ("canonical", "Canonical Flat-7", 7, RulesetConfig::canonical(), None),
        ("choice-turn-order", "Choice Per Turn (Move/Play)", 7, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
            r
        }, None),
        ("play-then-move", "Play First, Then Move", 7, {
            let mut r = RulesetConfig::canonical();
            r.turn_order_mode = TurnOrderMode::PlayThenMove;
            r
        }, None),
        ("adjacent-modify", "Adjacent-Only Board Modify", 7, {
            let mut r = RulesetConfig::canonical();
            r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
            r
        }, None),
        ("avatar-abilities", "Avatar 1-Power + 1-Time Ability", 7, {
            let mut r = RulesetConfig::canonical();
            r.avatar_single_power_goal = true;
            r.avatar_ability_charges = 1;
            r
        }, None),
        ("sabotage-cooldown", "Sabotage Cooldown (1 Round)", 7, {
            let mut r = RulesetConfig::canonical();
            r.sabotage_cooldown_turns = 1;
            r
        }, None),
        ("low-sabotage-12p", "Low-Sabotage 12-Power Deck", 7, RulesetConfig::canonical(), Some(low_sab_subset)),
        ("infinite-playmat", "Infinite Play Mat (37 Hex)", 7, RulesetConfig::infinite_playmat(), None),
        ("scoring-3-0-void-1", "High-Reward (+3/0, Void -1, T=9)", 9, {
            let mut r = RulesetConfig::canonical();
            r.match_points = 3;
            r.mismatch_points = 0;
            r.void_points = -1;
            r
        }, None),
    ];

    let mut rows = Vec::new();
    println!("=== Strategy & Fun Variant Harness ({games}g/cell) ===");
    for (vid, label, target, rs, sub) in &variants {
        for &p in &[2usize, 4usize] {
            let mut a_exp_vs_clb = vec![clb; p];
            a_exp_vs_clb[0] = exp;
            let r_ec = run_arena_match(&format!("vf-ec-{vid}-{p}p"), &a_exp_vs_clb, *target, rs, sub.as_deref(), games);

            let mut a_clb_vs_nov = vec![nov; p];
            a_clb_vs_nov[0] = clb;
            let r_cn = run_arena_match(&format!("vf-cn-{vid}-{p}p"), &a_clb_vs_nov, *target, rs, sub.as_deref(), games);

            let a_sym = vec![exp; p];
            let r_sym = run_arena_match(&format!("vf-sym-{vid}-{p}p"), &a_sym, *target, rs, sub.as_deref(), games);

            let total_p: f32 = r_sym.power_usage_totals.iter().sum::<u64>() as f32;
            let active_p = r_sym.power_usage_totals.iter().filter(|&&c| c > 0).count().max(2) as f32;
            let p_ent = if total_p > 0.0 {
                let h: f32 = r_sym
                    .power_usage_totals
                    .iter()
                    .filter(|&&c| c > 0)
                    .map(|&c| {
                        let pr = (c as f32) / total_p;
                        -pr * pr.ln()
                    })
                    .sum();
                h / active_p.ln()
            } else {
                0.0
            };

            let fair = 1.0 / (p as f32);
            let row = VariantFunRow {
                variant_id: (*vid).to_string(),
                label: (*label).to_string(),
                player_count: p,
                skill_gap_strong_vs_club: r_ec.win_rates[0] / fair,
                skill_gap_club_vs_novice: r_cn.win_rates[0] / fair,
                avg_turns: r_sym.avg_turns,
                avg_lead_changes: r_sym.avg_lead_changes,
                avg_spread: r_sym.avg_spread,
                avg_policy_entropy: r_sym.avg_policy_entropy,
                avg_sabotage: r_sym.avg_sabotage,
                sd_rate: r_sym.sd_rate,
                power_entropy: p_ent,
            };
            println!(
                "  {:<20} {p}P | Exp/Clb {:>4.2}x | Clb/Nov {:>4.2}x | Turns {:>4.1} | LeadChg {:>3.1} | Ent {:>4.2} | PwrDiv {:>4.2} | Sab {:>4.1}",
                vid,
                row.skill_gap_strong_vs_club,
                row.skill_gap_club_vs_novice,
                row.avg_turns,
                row.avg_lead_changes,
                row.avg_policy_entropy,
                row.power_entropy,
                row.avg_sabotage,
            );
            rows.push(row);
        }
    }

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create variants out parent");
    }
    std::fs::write(out_path, serde_json::to_string_pretty(&rows).unwrap())
        .expect("write variants json");
    println!("Saved Strategy & Fun variant report -> {}", out_path.display());
}

/// Measures raw network policy sharpness (normalized entropy, max prior prob) and mid-game value
/// calibration (`|V - 0.5|`) in `< 50ms` so training logs catch policy stagnation or value overfitting immediately!
pub fn measure_network_health(net: &FastNet) -> (f32, f32, f32) {
    let canon = RulesetConfig::canonical();
    let mut ent_sum = 0.0f32;
    let mut maxp_sum = 0.0f32;
    let mut v_std_sum = 0.0f32;
    let mut cnt = 0usize;
    for g in 0..16usize {
        let mut st = create_game(&format!("diag-ent-{g}"), 2, 7, canon.clone(), None);
        let mut rng = hash_seed(&format!("diag-r-{g}"));
        for _ in 0..32 {
            if matches!(st.phase, GamePhase::GameOver { .. }) {
                break;
            }
            let a = choose_ai_action(&st, AiDifficulty::Medium, &mut rng);
            apply_action_mut(&mut st, a).unwrap();
        }
        if !matches!(st.phase, GamePhase::GameOver { .. }) {
            let cand = get_candidate_actions(&st, &mut rng);
            if cand.len() >= 4 {
                let sf = encode_state(&st);
                let af = encode_actions(&st, &cand);
                let (ev, _, priors) = net.evaluate_with_logits(&sf, &af, 2);
                let h: f32 = priors.iter().filter(|&&p| p > 1e-6).map(|&p| -p * p.ln()).sum();
                let norm_h = h / (priors.len() as f32).ln();
                let mp = priors.iter().copied().fold(0.0f32, f32::max);
                ent_sum += norm_h;
                maxp_sum += mp;
                v_std_sum += (ev[0] - 0.5).abs();
                cnt += 1;
            }
        }
    }
    let d = cnt.max(1) as f32;
    (ent_sum / d, maxp_sum / d, v_std_sum / d)
}

/// Fast A/B search & network diagnostic: isolates raw policy quality, Gumbel vs FPU-PUCT
/// search scaling (`64x2` and `240x2`), and head-to-head checkpoint progression!
pub fn run_search_diagnostics(checkpoints: &[(String, FastNet)], games: usize) {
    let canon = RulesetConfig::canonical();
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);
    let med = SeatAgent::Heuristic(AiDifficulty::Medium);

    println!("=== Search & Network Diagnostic ({games}g/match) ===");
    for (name, net) in checkpoints {
        let (norm_ent, max_p, v_spread) = measure_network_health(net);
        println!(
            "\n--- Checkpoint: {name} (Raw Policy NormEnt={norm_ent:.3}, MaxP={max_p:.3}, |V-0.5|={v_spread:.3}) ---"
        );

        let mk_cfg = |sims: usize, dets: usize, use_gumbel: bool, top_k: usize| MctsConfig {
            simulations: sims,
            determinizations: dets,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.0,
            use_gumbel,
            gumbel_top_k: top_k,
            gumbel_noise: false,
            prune_policy_target: false,
        };

        let modes: [(&str, MctsConfig); 5] = [
            ("Policy-Only (0)", mk_cfg(0, 1, false, 16)),
            ("Gumbel-16 @ 64x2", mk_cfg(64, 2, true, 16)),
            ("FPU-PUCT  @ 64x2", mk_cfg(64, 2, false, 16)),
            ("Gumbel-16 @ 240x2", mk_cfg(240, 2, true, 16)),
            ("FPU-PUCT  @ 240x2", mk_cfg(240, 2, false, 16)),
        ];

        for (mlabel, cfg) in &modes {
            let az = SeatAgent::AlphaZero { net, cfg: *cfg };
            let r2h = run_arena_match(&format!("dg-{name}-{mlabel}-2h"), &[az, hard], 7, &canon, None, games);
            let r4h = run_arena_match(
                &format!("dg-{name}-{mlabel}-4h"),
                &[az, hard, hard, hard],
                7,
                &canon,
                None,
                games,
            );
            let r2m = run_arena_match(&format!("dg-{name}-{mlabel}-2m"), &[az, med], 7, &canon, None, games);
            println!(
                "  {:<18} | 2P vs Med {:>5.1}% | 2P vs Hard {:>5.1}% | 4P vs 3xHard {:>5.1}% (fair 25%)",
                mlabel,
                r2m.win_rates[0] * 100.0,
                r2h.win_rates[0] * 100.0,
                r4h.win_rates[0] * 100.0,
            );
        }

        // Direct head-to-head: FPU-PUCT vs Gumbel-16 on same checkpoint @ 64x2
        let puct = SeatAgent::AlphaZero { net, cfg: mk_cfg(64, 2, false, 16) };
        let gumb = SeatAgent::AlphaZero { net, cfg: mk_cfg(64, 2, true, 16) };
        let h2h = run_arena_match(&format!("dg-{name}-puct-vs-gumb"), &[puct, gumb], 7, &canon, None, games);
        println!(
            "  H2H 64x2: FPU-PUCT vs Gumbel-16 = {:>5.1}% vs {:>5.1}%",
            h2h.win_rates[0] * 100.0,
            h2h.win_rates[1] * 100.0,
        );
    }

    if checkpoints.len() >= 2 {
        let (n0, net0) = &checkpoints[0];
        let (n1, net1) = &checkpoints[checkpoints.len() - 1];
        let cfg = MctsConfig {
            simulations: 64,
            determinizations: 2,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.0,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
        };
        let a0 = SeatAgent::AlphaZero { net: net0, cfg };
        let a1 = SeatAgent::AlphaZero { net: net1, cfg };
        let r = run_arena_match("dg-ckpt-h2h", &[a1, a0], 7, &canon, None, games);
        println!(
            "\n=== Checkpoint H2H (FPU-PUCT 64x2): {n1} vs {n0} = {:>5.1}% vs {:>5.1}% ===",
            r.win_rates[0] * 100.0,
            r.win_rates[1] * 100.0,
        );
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceLabRow {
    pub stage: u8,
    pub id: String,
    pub label: String,
    pub category: String,
    pub target_points: i16,
    pub player_count: usize,
    pub exp_vs_clb_lift: f32,
    pub clb_vs_nov_lift: f32,
    pub clb_vs_nov_wr: f32,
    pub avg_turns: f32,
    pub avg_lead_changes: f32,
    pub avg_spread: f32,
    pub avg_policy_entropy: f32,
    pub avg_sabotage: f32,
    pub avg_dead_ends: f32,
    pub avg_voids: f32,
    pub sd_rate: f32,
    pub draw_rate: f32,
    pub power_entropy: f32,
    pub goldilocks_score: f32,
    #[serde(default)]
    pub avg_sanctuary_self: f32,
    #[serde(default)]
    pub avg_sanctuary_perimeter: f32,
    #[serde(default)]
    pub avg_void_swaps: f32,
    #[serde(default)]
    pub avg_void_keeps: f32,
}

fn compute_goldilocks_score(
    p: usize,
    exp_clb: f32,
    clb_nov: f32,
    turns: f32,
    lead_changes: f32,
    sd_plus_draw: f32,
    ent: f32,
) -> f32 {
    // Mike's Tabletop Fun Guardrails scaled across 2P..6P:
    // - Pacing: 28..75 turns (sweet spot 35..65)
    // - Mixed-skill Clb/Nov: Club wins meaningfully over Novice without shutting them out
    // - Top-end Exp/Clb: rewards mastery without turning into chess
    // - Same-level drama: 2.8..7.5+ lead changes
    // - Clean endings: SD + Draw <= 10%
    // - Decision richness: Ent >= 0.67
    let band_score = |v: f32, lo: f32, hi: f32, slack: f32| -> f32 {
        if v >= lo && v <= hi {
            1.0
        } else if v < lo {
            (1.0 - (lo - v) / slack).clamp(0.0, 1.0)
        } else {
            (1.0 - (v - hi) / slack).clamp(0.0, 1.0)
        }
    };
    let pf = (p.clamp(2, 6) - 2) as f32;
    let s_turns = band_score(turns, 28.0, 75.0, 35.0);
    let s_exp = band_score(exp_clb, 1.20 + pf * 0.05, 1.85 + pf * 0.25, 0.70 + pf * 0.15);
    let s_nov = band_score(clb_nov, 1.30 + pf * 0.22, 1.72 + pf * 0.52, 0.50 + pf * 0.20);
    let s_lead = band_score(lead_changes, 2.8, 7.5 + pf * 0.8, 2.8);
    let s_clean = (1.0 - (sd_plus_draw - 0.10).max(0.0) / 0.45).clamp(0.0, 1.0);
    let s_ent = ((ent - 0.58) / 0.12).clamp(0.0, 1.0);

    s_turns * 24.0 + s_exp * 18.0 + s_nov * 16.0 + s_lead * 16.0 + s_clean * 18.0 + s_ent * 8.0
}

struct LabConfig {
    stage: u8,
    id: String,
    label: String,
    category: String,
    target: i16,
    ruleset: RulesetConfig,
    player_counts: Vec<usize>,
}

/// v5 Deep Permutation Balance Lab (16 Powers Locked, +3 Match Locked):
/// - `--stage 1`: Gen-1 Fast Early-Abort Screen across `2P, 4P, 6P` (all 8 `{0,-1}^3` hazards, Void/Ricochet,
///                Sanctuary on Know-How vs Deviance, SwapNoRotate, Luck Draw2/Draw3, Command Pos/3-step, ChoicePerTurn)
/// - `--stage 2`: Gen-2 Full Deep Permutation Matrix across ALL 5 player counts (`2P, 3P, 4P, 5P, 6P`)
/// - `--stage 3`: Play Mat Tiebreaker (`Open vs 18L / 9L / 0L` with identical base rules) across ALL 5 player counts (`2P..6P`)
pub fn run_balance_lab(net: &FastNet, stage_filter: u8, games: usize, out_path: &std::path::Path) {
    let nov = SeatAgent::az_tier(net, AlphaZeroTier::Novice);
    let clb_32 = SeatAgent::AlphaZero {
        net,
        cfg: MctsConfig {
            simulations: 32,
            determinizations: 1,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.20,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
        },
    };
    let clb = SeatAgent::az_tier(net, AlphaZeroTier::Club);
    let exp = SeatAgent::AlphaZero {
        net,
        cfg: MctsConfig {
            simulations: 64,
            determinizations: 2,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: 0.05,
            use_gumbel: false,
            gumbel_top_k: 16,
            gumbel_noise: false,
            prune_policy_target: false,
        },
    };

    let mk_v5 = |mis: i16, de: i16, vp: i16, choice: bool, adj: bool| {
        let mut r = RulesetConfig::canonical();
        r.match_points = 3;
        r.mismatch_points = mis;
        r.dead_end_penalty = de;
        r.void_points = vp;
        if choice {
            r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
        }
        if adj {
            r.board_modify_scope = BoardModifyScope::AdjacentToAnyPlayer;
        }
        r
    };

    let p_screen = vec![2usize, 4, 6];
    let p_all = vec![2usize, 3, 4, 5, 6];

    let mut configs: Vec<LabConfig> = Vec::new();
    let mut push_cfg = |stage: u8,
                        id: String,
                        label: String,
                        category: &str,
                        target: i16,
                        ruleset: RulesetConfig,
                        player_counts: Vec<usize>| {
        configs.push(LabConfig {
            stage,
            id,
            label,
            category: category.to_string(),
            target,
            ruleset,
            player_counts,
        });
    };

    // STAGE 1: Gen-1 Fast Early-Abort Screen across 2P, 4P, 6P
    if stage_filter == 1 {
        // Complete {0, -1}^3 hazard grid on +3 Match + AdjModify T=11
        for &(mis, de, vp) in &[
            (0i16, 0i16, 0i16),
            (0, 0, -1),
            (0, -1, 0),
            (0, -1, -1),
            (-1, 0, 0),
            (-1, 0, -1),
            (-1, -1, 0),
            (-1, -1, -1),
        ] {
            push_cfg(
                1,
                format!("g1-haz-{mis}_{de}_{vp}"),
                format!("+3 Match | Mis:{mis} DE:{de} Void:{vp} (Adj T=11)"),
                "HazardGrid",
                11,
                mk_v5(mis, de, vp, false, true),
                p_screen.clone(),
            );
        }
        // Void & Hazard Navigation checks (on -1/-1/-1)
        push_cfg(1, "g1-void-keep".into(), "Void = KeepGoal (DeadEnd) (-1/-1/-1 T=11)".into(), "VoidHazard", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.void_behavior = VoidBehavior::KeepGoal;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-void-optswap".into(), "Void = Optional Swap (-1/-1/-1 T=11)".into(), "VoidHazard", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.void_behavior = VoidBehavior::OptionalSwap;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-ricochet".into(), "Hazard = Ricochet Bounce (-1/-1/-1 T=11)".into(), "VoidHazard", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-rico-optswap".into(), "Ricochet + Optional Void Swap (-1/-1/-1 T=11)".into(), "VoidHazard", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.void_behavior = VoidBehavior::OptionalSwap;
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            r
        }, p_screen.clone());

        // Power Rework Early-Abort Checks (on -1/-1/-1 + AdjModify T=11)
        push_cfg(1, "g1-sanc-kh".into(), "Know-How -> Sanctuary (Self/Perim) T=11".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.know_how_mode = KnowHowMode::Sanctuary;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-sanc-dev".into(), "Deviance -> Sanctuary (Self/Perim) T=11".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.deviance_mode = DevianceMode::Sanctuary;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-dev-norot".into(), "Deviance = SwapNoRotate T=11".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.deviance_mode = DevianceMode::SwapNoRotate;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-luck-d2k3".into(), "Luck = Draw 2, Keep 3 T=11".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.luck_mode = LuckMode::Draw2Keep3;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-luck-d3k3".into(), "Luck = Draw 3, Keep 3 T=11".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.luck_mode = LuckMode::Draw3Keep3;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-cmd-pos3".into(), "Command = Positional 3-step T=11".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 3;
            r
        }, p_screen.clone());
        push_cfg(1, "g1-choice-bundle".into(), "Choice + Adj + Sanc(KH) + Luck3 + CmdPos3 T=13".into(), "ChoiceBundle", 13, {
            let mut r = mk_v5(-1, -1, -1, true, true);
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.deviance_mode = DevianceMode::SwapNoRotate;
            r.luck_mode = LuckMode::Draw3Keep3;
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 3;
            r
        }, p_screen.clone());
    }

    // STAGE 2: Full Deep Permutation Matrix across ALL 5 Player Counts (2P, 3P, 4P, 5P, 6P)
    if stage_filter == 0 || stage_filter == 2 {
        // 2A. Complete {0, -1}^3 Hazard Penalty Cube (all 8 permutations on +3 Match + AdjModify T=11)
        for &(mis, de, vp) in &[
            (0i16, 0i16, 0i16),
            (0, 0, -1),
            (0, -1, 0),
            (0, -1, -1),
            (-1, 0, 0),
            (-1, 0, -1),
            (-1, -1, 0),
            (-1, -1, -1),
        ] {
            push_cfg(
                2,
                format!("haz-{mis}_{de}_{vp}-t11"),
                format!("+3 Match | Mis:{mis} DE:{de} Void:{vp} (Move-First T=11)"),
                "HazardCube",
                11,
                mk_v5(mis, de, vp, false, true),
                p_all.clone(),
            );
        }

        // 2B. Point Target Sweep across Top Hazard Profiles × Move-First vs Choice-Per-Turn
        for &(tag, lbl, mis, de, vp) in &[
            ("all1", "All-Haz -1 (-1/-1/-1)", -1i16, -1i16, -1i16),
            ("mde1", "Mis/DE -1, Void 0 (-1/-1/0)", -1, -1, 0),
            ("dev1", "Mis 0, DE/Void -1 (0/-1/-1)", 0, -1, -1),
        ] {
            for &t in &[9i16, 13] {
                push_cfg(
                    2,
                    format!("tgt-mp-{tag}-t{t}"),
                    format!("Move-First + {lbl} T={t}"),
                    "TargetSweep",
                    t,
                    mk_v5(mis, de, vp, false, true),
                    p_all.clone(),
                );
            }
            for &t in &[11i16, 13, 15] {
                push_cfg(
                    2,
                    format!("tgt-ch-{tag}-t{t}"),
                    format!("Choice-Per-Turn + {lbl} T={t}"),
                    "TargetSweep",
                    t,
                    mk_v5(mis, de, vp, true, true),
                    p_all.clone(),
                );
            }
        }

        // 2C. Dead-End & Void Mechanics Factorial (3 VoidBehavior × 2 HazardMoveMode on -1/-1/-1 T=11)
        for &(vid, vlbl, vb) in &[
            ("rep", "ReplaceGoal", VoidBehavior::ReplaceGoal),
            ("keep", "KeepGoal (Void=DE)", VoidBehavior::KeepGoal),
            ("opt", "OptionalSwap", VoidBehavior::OptionalSwap),
        ] {
            for &(hid, hlbl, hm) in &[
                ("stop", "StopOnHazard", HazardMoveMode::StopOnHazard),
                ("rico", "Ricochet", HazardMoveMode::Ricochet),
            ] {
                if vid == "rep" && hid == "stop" {
                    continue; // already covered in 2A as haz--1_-1_-1-t11
                }
                let mut r = mk_v5(-1, -1, -1, false, true);
                r.void_behavior = vb;
                r.hazard_move_mode = hm;
                push_cfg(
                    2,
                    format!("vh-{vid}-{hid}-t11"),
                    format!("Void:{vlbl} + {hlbl} (-1/-1/-1 T=11)"),
                    "VoidHazard",
                    11,
                    r,
                    p_all.clone(),
                );
            }
        }
        // Also test Ricochet + OptionalSwap on Choice-Per-Turn (T=13)
        {
            let mut r = mk_v5(-1, -1, -1, true, true);
            r.void_behavior = VoidBehavior::OptionalSwap;
            r.hazard_move_mode = HazardMoveMode::Ricochet;
            push_cfg(2, "vh-ch-opt-rico-t13".into(), "Choice + Void:OptionalSwap + Ricochet T=13".into(), "VoidHazard", 13, r, p_all.clone());
        }

        // 2D. 16-Power Rework Factorial (isolated & paired on -1/-1/-1 + AdjModify T=11)
        push_cfg(2, "pw-sanc-kh".into(), "Know-How -> Sanctuary (keep Deviance)".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.know_how_mode = KnowHowMode::Sanctuary;
            r
        }, p_all.clone());
        push_cfg(2, "pw-sanc-kh-norot".into(), "Know-How -> Sanctuary + Deviance SwapNoRotate".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.deviance_mode = DevianceMode::SwapNoRotate;
            r
        }, p_all.clone());
        push_cfg(2, "pw-sanc-dev".into(), "Deviance -> Sanctuary (keep Know-How)".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.deviance_mode = DevianceMode::Sanctuary;
            r
        }, p_all.clone());
        push_cfg(2, "pw-sanc-dev-khdraw".into(), "Deviance -> Sanctuary + Know-How Remove+Draw".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.deviance_mode = DevianceMode::Sanctuary;
            r.know_how_mode = KnowHowMode::RemoveAndDraw;
            r
        }, p_all.clone());
        push_cfg(2, "pw-dev-norot".into(), "Deviance = SwapNoRotate (solo)".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.deviance_mode = DevianceMode::SwapNoRotate;
            r
        }, p_all.clone());
        push_cfg(2, "pw-kh-draw".into(), "Know-How = Remove+Draw (solo)".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.know_how_mode = KnowHowMode::RemoveAndDraw;
            r
        }, p_all.clone());
        push_cfg(2, "pw-luck-d2k3".into(), "Luck = Draw 2, Keep 3".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.luck_mode = LuckMode::Draw2Keep3;
            r
        }, p_all.clone());
        push_cfg(2, "pw-luck-d3k3".into(), "Luck = Draw 3, Keep 3".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.luck_mode = LuckMode::Draw3Keep3;
            r
        }, p_all.clone());
        push_cfg(2, "pw-cmd-c3".into(), "Command = Canonical 3-step".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.command_steps = 3;
            r
        }, p_all.clone());
        push_cfg(2, "pw-cmd-p5".into(), "Command = Positional-Only 5-step".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.command_mode = CommandMode::PositionalOnly;
            r
        }, p_all.clone());
        push_cfg(2, "pw-cmd-p3".into(), "Command = Positional-Only 3-step".into(), "PowerRework", 11, {
            let mut r = mk_v5(-1, -1, -1, false, true);
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 3;
            r
        }, p_all.clone());

        // 2E. Complete Integrated Candidate Bundles (Move-First & Choice-Per-Turn × Adj vs AnyBoard)
        let mk_bundle_kh = |choice: bool, adj: bool, mis: i16, de: i16, vp: i16, luck: LuckMode, vb: VoidBehavior, hm: HazardMoveMode| {
            let mut r = mk_v5(mis, de, vp, choice, adj);
            r.know_how_mode = KnowHowMode::Sanctuary;
            r.deviance_mode = DevianceMode::SwapNoRotate;
            r.luck_mode = luck;
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 3;
            r.void_behavior = vb;
            r.hazard_move_mode = hm;
            r
        };
        let mk_bundle_dev = |choice: bool, adj: bool, mis: i16, de: i16, vp: i16, luck: LuckMode, vb: VoidBehavior, hm: HazardMoveMode| {
            let mut r = mk_v5(mis, de, vp, choice, adj);
            r.deviance_mode = DevianceMode::Sanctuary;
            r.know_how_mode = KnowHowMode::RemoveAndDraw;
            r.luck_mode = luck;
            r.command_mode = CommandMode::PositionalOnly;
            r.command_steps = 3;
            r.void_behavior = vb;
            r.hazard_move_mode = hm;
            r
        };

        push_cfg(2, "bnd-mp-sancKH-d3-t9".into(), "Bundle MP-KH: Adj + (-1/-1/-1) + Sanc(KH)+NoRot+Luck3+CmdP3 T=9".into(), "ChampionBundle", 9, mk_bundle_kh(false, true, -1, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
        push_cfg(2, "bnd-mp-sancKH-d2-t9".into(), "Bundle MP-KH-D2: Adj + (-1/-1/-1) + Sanc(KH)+NoRot+Luck2+CmdP3 T=9".into(), "ChampionBundle", 9, mk_bundle_kh(false, true, -1, -1, -1, LuckMode::Draw2Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
        push_cfg(2, "bnd-mp-sancDev-d3-t9".into(), "Bundle MP-Dev: Adj + (-1/-1/-1) + Sanc(Dev)+KHDraw+Luck3+CmdP3 T=9".into(), "ChampionBundle", 9, mk_bundle_dev(false, true, -1, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
        push_cfg(2, "bnd-mp-sancKH-optRico-t9".into(), "Bundle MP-KH + OptVoid + Ricochet T=9".into(), "ChampionBundle", 9, mk_bundle_kh(false, true, -1, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::OptionalSwap, HazardMoveMode::Ricochet), p_all.clone());
        push_cfg(2, "bnd-mp-sancKH-0m11-t11".into(), "Bundle MP-KH + (0/-1/-1) T=11".into(), "ChampionBundle", 11, mk_bundle_kh(false, true, 0, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
        push_cfg(2, "bnd-mp-sancKH-any-t9".into(), "Bundle MP-KH (AnyBoard control) T=9".into(), "ChampionBundle", 9, mk_bundle_kh(false, false, -1, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
        push_cfg(2, "bnd-ch-sancKH-d3-t13".into(), "Bundle Choice-KH: Choice+Adj+(-1/-1/-1)+Sanc(KH)+NoRot+Luck3+CmdP3 T=13".into(), "ChampionBundle", 13, mk_bundle_kh(true, true, -1, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
        push_cfg(2, "bnd-ch-sancDev-d3-t13".into(), "Bundle Choice-Dev: Choice+Adj+(-1/-1/-1)+Sanc(Dev)+KHDraw+Luck3+CmdP3 T=13".into(), "ChampionBundle", 13, mk_bundle_dev(true, true, -1, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
        push_cfg(2, "bnd-ch-sancKH-optRico-t13".into(), "Bundle Choice-KH + OptVoid + Ricochet T=13".into(), "ChampionBundle", 13, mk_bundle_kh(true, true, -1, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::OptionalSwap, HazardMoveMode::Ricochet), p_all.clone());
        push_cfg(2, "bnd-ch-sancKH-0m11-t13".into(), "Bundle Choice-KH + (0/-1/-1) T=13".into(), "ChampionBundle", 13, mk_bundle_kh(true, true, 0, -1, -1, LuckMode::Draw3Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
        push_cfg(2, "bnd-ch-sancKH-d2-t13".into(), "Bundle Choice-KH + Luck Draw2Keep3 T=13".into(), "ChampionBundle", 13, mk_bundle_kh(true, true, -1, -1, -1, LuckMode::Draw2Keep3, VoidBehavior::ReplaceGoal, HazardMoveMode::StopOnHazard), p_all.clone());
    }

    // STAGE 3: Play Mat Tiebreaker across ALL 5 Player Counts (2P..6P) — IDENTICAL BASE RULES ONLY!
    if stage_filter == 0 || stage_filter == 3 {
        let tiebreak_bases: Vec<(&str, &str, i16, RulesetConfig)> = vec![
            (
                "tb-mp-kh",
                "Move-First + Adj + (-1/-1/-1) + Sanc(KH)+NoRot+Luck3+CmdP3",
                9,
                {
                    let mut r = mk_v5(-1, -1, -1, false, true);
                    r.know_how_mode = KnowHowMode::Sanctuary;
                    r.deviance_mode = DevianceMode::SwapNoRotate;
                    r.luck_mode = LuckMode::Draw3Keep3;
                    r.command_mode = CommandMode::PositionalOnly;
                    r.command_steps = 3;
                    r
                },
            ),
            (
                "tb-mp-dev",
                "Move-First + Adj + (-1/-1/-1) + Sanc(Dev)+KHDraw+Luck3+CmdP3",
                9,
                {
                    let mut r = mk_v5(-1, -1, -1, false, true);
                    r.deviance_mode = DevianceMode::Sanctuary;
                    r.know_how_mode = KnowHowMode::RemoveAndDraw;
                    r.luck_mode = LuckMode::Draw3Keep3;
                    r.command_mode = CommandMode::PositionalOnly;
                    r.command_steps = 3;
                    r
                },
            ),
            (
                "tb-mp-optRico",
                "Move-First + Adj + (-1/-1/-1) + Sanc(KH)+OptVoid+Ricochet",
                9,
                {
                    let mut r = mk_v5(-1, -1, -1, false, true);
                    r.know_how_mode = KnowHowMode::Sanctuary;
                    r.deviance_mode = DevianceMode::SwapNoRotate;
                    r.luck_mode = LuckMode::Draw3Keep3;
                    r.command_mode = CommandMode::PositionalOnly;
                    r.command_steps = 3;
                    r.void_behavior = VoidBehavior::OptionalSwap;
                    r.hazard_move_mode = HazardMoveMode::Ricochet;
                    r
                },
            ),
            (
                "tb-ch-kh",
                "Choice + Adj + (-1/-1/-1) + Sanc(KH)+NoRot+Luck3+CmdP3",
                13,
                {
                    let mut r = mk_v5(-1, -1, -1, true, true);
                    r.know_how_mode = KnowHowMode::Sanctuary;
                    r.deviance_mode = DevianceMode::SwapNoRotate;
                    r.luck_mode = LuckMode::Draw3Keep3;
                    r.command_mode = CommandMode::PositionalOnly;
                    r.command_steps = 3;
                    r
                },
            ),
            (
                "tb-ch-dev",
                "Choice + Adj + (-1/-1/-1) + Sanc(Dev)+KHDraw+Luck3+CmdP3",
                13,
                {
                    let mut r = mk_v5(-1, -1, -1, true, true);
                    r.deviance_mode = DevianceMode::Sanctuary;
                    r.know_how_mode = KnowHowMode::RemoveAndDraw;
                    r.luck_mode = LuckMode::Draw3Keep3;
                    r.command_mode = CommandMode::PositionalOnly;
                    r.command_steps = 3;
                    r
                },
            ),
            (
                "tb-ch-optRico",
                "Choice + Adj + (-1/-1/-1) + Sanc(KH)+OptVoid+Ricochet",
                13,
                {
                    let mut r = mk_v5(-1, -1, -1, true, true);
                    r.know_how_mode = KnowHowMode::Sanctuary;
                    r.deviance_mode = DevianceMode::SwapNoRotate;
                    r.luck_mode = LuckMode::Draw3Keep3;
                    r.command_mode = CommandMode::PositionalOnly;
                    r.command_steps = 3;
                    r.void_behavior = VoidBehavior::OptionalSwap;
                    r.hazard_move_mode = HazardMoveMode::Ricochet;
                    r
                },
            ),
        ];

        for (bid, blbl, t, base_r) in tiebreak_bases {
            for (pm_id, pm_lbl, rim_opt) in [
                ("pm18", "PlayMat 18L", Some(PlaymatRimMode::Full18Loops)),
                ("pm9", "PlayMat 9L", Some(PlaymatRimMode::Half9Loops)),
                ("pm0", "PlayMat 0L", Some(PlaymatRimMode::NoLoops)),
            ] {
                let mut r = base_r.clone();
                if let Some(rim) = rim_opt {
                    r.infinite_playmat = true;
                    r.playmat_rim_mode = rim;
                    r.board_radius_limit = Some(labyrinth_rules::hex::INFINITE_PLAYMAT_RADIUS);
                }
                push_cfg(
                    3,
                    format!("{bid}-{pm_id}"),
                    format!("{pm_lbl} | {blbl} T={t}"),
                    "PlayMatTiebreaker",
                    t,
                    r,
                    p_all.clone(),
                );
            }
        }
    }

    let total_runs: usize = configs.iter().map(|c| c.player_counts.len()).sum();
    println!(
        "=== v5 Balance Exploration Lab (Stage {stage_filter}, {} configs / {total_runs} table runs, {games}g/match) ===",
        configs.len()
    );
    let mut rows = Vec::with_capacity(total_runs);

    for (idx, cfg) in configs.iter().enumerate() {
        for &p in &cfg.player_counts {
            let mut a_ec = vec![clb_32; p];
            a_ec[0] = exp;
            let r_ec = run_arena_match(
                &format!("v5-ec-{}-{p}p", cfg.id),
                &a_ec,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            );

            let mut a_cn = vec![nov; p];
            a_cn[0] = clb;
            let r_cn = run_arena_match(
                &format!("v5-cn-{}-{p}p", cfg.id),
                &a_cn,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            );

            let a_sym = vec![clb; p];
            let r_sym = run_arena_match(
                &format!("v5-sym-{}-{p}p", cfg.id),
                &a_sym,
                cfg.target,
                &cfg.ruleset,
                None,
                games,
            );

            let total_p: f32 = r_sym.power_usage_totals.iter().sum::<u64>() as f32;
            let active_p = r_sym.power_usage_totals.iter().filter(|&&c| c > 0).count().max(2) as f32;
            let p_ent = if total_p > 0.0 {
                let h: f32 = r_sym
                    .power_usage_totals
                    .iter()
                    .filter(|&&c| c > 0)
                    .map(|&c| {
                        let pr = (c as f32) / total_p;
                        -pr * pr.ln()
                    })
                    .sum();
                h / active_p.ln()
            } else {
                0.0
            };

            let fair = 1.0 / (p as f32);
            let exp_lift = r_ec.win_rates[0] / fair;
            let clb_lift = r_cn.win_rates[0] / fair;
            let gs = compute_goldilocks_score(
                p,
                exp_lift,
                clb_lift,
                r_sym.avg_turns,
                r_sym.avg_lead_changes,
                r_sym.sd_rate + r_sym.draw_rate,
                r_sym.avg_policy_entropy,
            );
            let mut extra = String::new();
            if r_sym.avg_sanctuary_self + r_sym.avg_sanctuary_perimeter > 0.0 {
                extra.push_str(&format!(
                    " | Sanc S:{:.1}/P:{:.1}",
                    r_sym.avg_sanctuary_self, r_sym.avg_sanctuary_perimeter
                ));
            }
            if r_sym.avg_void_swaps + r_sym.avg_void_keeps > 0.0 {
                extra.push_str(&format!(
                    " | Void Sw:{:.1}/Kp:{:.1}",
                    r_sym.avg_void_swaps, r_sym.avg_void_keeps
                ));
            }
            println!(
                "  [{:>2}/{}] {:<26} {p}P | Score {:>4.1} | Exp/C {:>4.2}x | C/N {:>4.2}x ({:>3.0}%) | Turns {:>5.1} | Lead {:>4.1} | SD {:>3.0}% Drw {:>3.0}% | Ent {:>4.2} | Sab {:>4.1}{}",
                idx + 1,
                configs.len(),
                cfg.id,
                gs,
                exp_lift,
                clb_lift,
                r_cn.win_rates[0] * 100.0,
                r_sym.avg_turns,
                r_sym.avg_lead_changes,
                r_sym.sd_rate * 100.0,
                r_sym.draw_rate * 100.0,
                r_sym.avg_policy_entropy,
                r_sym.avg_sabotage,
                extra,
            );
            rows.push(BalanceLabRow {
                stage: cfg.stage,
                id: cfg.id.clone(),
                label: cfg.label.clone(),
                category: cfg.category.clone(),
                target_points: cfg.target,
                player_count: p,
                exp_vs_clb_lift: exp_lift,
                clb_vs_nov_lift: clb_lift,
                clb_vs_nov_wr: r_cn.win_rates[0],
                avg_turns: r_sym.avg_turns,
                avg_lead_changes: r_sym.avg_lead_changes,
                avg_spread: r_sym.avg_spread,
                avg_policy_entropy: r_sym.avg_policy_entropy,
                avg_sabotage: r_sym.avg_sabotage,
                avg_dead_ends: r_sym.avg_dead_ends,
                avg_voids: r_sym.avg_voids,
                sd_rate: r_sym.sd_rate,
                draw_rate: r_sym.draw_rate,
                power_entropy: p_ent,
                goldilocks_score: gs,
                avg_sanctuary_self: r_sym.avg_sanctuary_self,
                avg_sanctuary_perimeter: r_sym.avg_sanctuary_perimeter,
                avg_void_swaps: r_sym.avg_void_swaps,
                avg_void_keeps: r_sym.avg_void_keeps,
            });
        }
    }

    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).expect("create balance-lab parent");
    }
    std::fs::write(out_path, serde_json::to_string_pretty(&rows).unwrap())
        .expect("write balance-lab json");
    println!("Saved v5 Balance Exploration Lab JSON -> {}", out_path.display());
}
