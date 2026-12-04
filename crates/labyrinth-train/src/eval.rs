use crate::model::FastNet;
use crate::selfplay::build_subset_deck;
use labyrinth_ai::heuristic::{choose_ai_action, AiDifficulty};
use labyrinth_ai::mcts::{run_mcts, AlphaZeroTier, MctsConfig};
use labyrinth_deck::hash_seed;
use labyrinth_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use labyrinth_rules::types::{
    ConnectivityMode, DeckExhaustionMode, GamePhase, PlacementOverflowMode, Power, RulesetConfig,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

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
                dirichlet_alpha: 0.35,
                dirichlet_eps: 0.0,
                temperature: 0.0,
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
    pub avg_spread: f32,
    pub avg_dead_ends: f32,
    pub avg_voids: f32,
    pub avg_sabotage: f32,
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
    let results: Vec<(Vec<f32>, u32, bool, f32, u32, u32, u32)> = (0..games)
        .into_par_iter()
        .map(|g| {
            let seed = format!("arena-{label}-{n}p-T{target_points}-{g}");
            let prebuilt = power_subset.map(|sub| build_subset_deck(&seed, sub));
            let mut state = create_game(&seed, n, target_points, ruleset.clone(), prebuilt);
            let mut rng = hash_seed(&format!("play:{seed}"));
            let rot = g % n;

            let mut steps = 0usize;
            while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 3500 {
                let actor = get_acting_player_index(&state).unwrap() as usize;
                let orig_agent_idx = (actor + rot) % n;
                let action = match agents[orig_agent_idx] {
                    SeatAgent::Heuristic(diff) => choose_ai_action(&state, diff, &mut rng),
                    SeatAgent::AlphaZero { net, cfg } => {
                        run_mcts(&state, net, &cfg, &mut rng).chosen_action
                    }
                };
                apply_action_mut(&mut state, action).expect("arena action legal");
                steps += 1;
            }

            let mut wins = vec![0.0f32; n];
            if let GamePhase::GameOver { winner_ids, .. } = &state.phase {
                if !winner_ids.is_empty() {
                    let share = 1.0 / (winner_ids.len() as f32);
                    for &wid in winner_ids {
                        let orig = (wid as usize + rot) % n;
                        wins[orig] += share;
                    }
                }
            }
            let max_s = state.players.iter().map(|p| p.score).max().unwrap_or(0);
            let min_s = state.players.iter().map(|p| p.score).min().unwrap_or(0);
            (
                wins,
                state.turn,
                state.telemetry.sudden_death_triggered,
                (max_s - min_s) as f32,
                state.telemetry.dead_ends,
                state.telemetry.voids,
                state.telemetry.sabotage_powers,
            )
        })
        .collect();

    let mut total_wins = vec![0.0f32; n];
    let mut turn_sum = 0.0f32;
    let mut sd_sum = 0.0f32;
    let mut spread_sum = 0.0f32;
    let mut de_sum = 0.0f32;
    let mut void_sum = 0.0f32;
    let mut sab_sum = 0.0f32;

    for (w, t, sd, sp, de, v, sab) in results {
        for i in 0..n {
            total_wins[i] += w[i];
        }
        turn_sum += t as f32;
        if sd {
            sd_sum += 1.0;
        }
        spread_sum += sp;
        de_sum += de as f32;
        void_sum += v as f32;
        sab_sum += sab as f32;
    }

    let denom = games.max(1) as f32;
    ArenaMatchResult {
        win_rates: total_wins.into_iter().map(|w| w / denom).collect(),
        avg_turns: turn_sum / denom,
        sd_rate: sd_sum / denom,
        avg_spread: spread_sum / denom,
        avg_dead_ends: de_sum / denom,
        avg_voids: void_sum / denom,
        avg_sabotage: sab_sum / denom,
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
    pub vs_prev_best_2p: Option<f32>,
    pub ood_sub_a_2p_vs_hard: f32,
    pub ood_sub_b_2p_vs_hard: f32,
    pub ood_playmat_3p_vs_hard: f32,
    pub ood_sd_4p_vs_med: f32,
    pub ood_skyscraper_3p_vs_med: f32,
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

    let sub_a = ood_power_subset_a();
    let sub_b = ood_power_subset_b();

    // Canonical suite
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

    let vs_prev_best_2p = prev_best.map(|pb| {
        let pb_agent = SeatAgent::az_eval(pb, sims, if sims >= 64 { 2 } else { 1 });
        run_arena_match("eval-prev", &[az, pb_agent], 7, &canon, None, games_per_match).win_rates[0]
    });

    // Held-out OOD Robustness suite
    let ood_games = (games_per_match * 3 / 4).max(12);
    let r_suba = run_arena_match("ood-suba", &[az, hard], 7, &canon, Some(&sub_a), ood_games);
    let r_subb = run_arena_match("ood-subb", &[az, hard], 7, &canon, Some(&sub_b), ood_games);
    let r_pm = run_arena_match("ood-pm3", &[az, hard, hard], 7, &playmat, None, ood_games);
    let r_sd = run_arena_match("ood-sd4", &[az, med, med, med], 7, &sd_only, None, ood_games);
    let r_sky = run_arena_match("ood-sky3", &[az, med, med], 7, &skyscraper, None, ood_games);

    // Anchored Elo calculation
    let elo_2e = ANCHOR_EASY_ELO + win_rate_to_elo_delta(r_2e.win_rates[0]);
    let elo_2m = ANCHOR_MED_ELO + win_rate_to_elo_delta(r_2m.win_rates[0]);
    let elo_2h = ANCHOR_HARD_ELO + win_rate_to_elo_delta(r_2h.win_rates[0]);
    let elo_4m = ANCHOR_MED_ELO + multiplayer_win_rate_to_elo_delta(r_4m.win_rates[0], 4);
    let elo_4h = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(r_4h.win_rates[0], 4);
    let canon_elo = 0.10 * elo_2e + 0.25 * elo_2m + 0.30 * elo_2h + 0.15 * elo_4m + 0.20 * elo_4h;

    let elo_suba = ANCHOR_HARD_ELO + win_rate_to_elo_delta(r_suba.win_rates[0]);
    let elo_subb = ANCHOR_HARD_ELO + win_rate_to_elo_delta(r_subb.win_rates[0]);
    let elo_pm = ANCHOR_HARD_ELO + multiplayer_win_rate_to_elo_delta(r_pm.win_rates[0], 3);
    let elo_sd = ANCHOR_MED_ELO + multiplayer_win_rate_to_elo_delta(r_sd.win_rates[0], 4);
    let elo_sky = ANCHOR_MED_ELO + multiplayer_win_rate_to_elo_delta(r_sky.win_rates[0], 3);
    let ood_elo = 0.25 * elo_suba + 0.25 * elo_subb + 0.20 * elo_pm + 0.15 * elo_sd + 0.15 * elo_sky;

    let combined_elo = 0.55 * canon_elo + 0.45 * ood_elo;

    RoundEvalReport {
        canon_2p_vs_easy: r_2e.win_rates[0],
        canon_2p_vs_med: r_2m.win_rates[0],
        canon_2p_vs_hard: r_2h.win_rates[0],
        canon_4p_vs_med: r_4m.win_rates[0],
        canon_4p_vs_hard: r_4h.win_rates[0],
        vs_prev_best_2p,
        ood_sub_a_2p_vs_hard: r_suba.win_rates[0],
        ood_sub_b_2p_vs_hard: r_subb.win_rates[0],
        ood_playmat_3p_vs_hard: r_pm.win_rates[0],
        ood_sd_4p_vs_med: r_sd.win_rates[0],
        ood_skyscraper_3p_vs_med: r_sky.win_rates[0],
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
