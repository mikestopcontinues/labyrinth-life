use labyrinth_ai::mcts::{MctsConfig, run_mcts};
use crate::model::FastNet;
use labyrinth_deck::hash_seed;
use labyrinth_rules::engine::{apply_action_mut, create_game, get_acting_player_index};
use labyrinth_ai::heuristic::{AiDifficulty, choose_ai_action};
use labyrinth_rules::types::{DeckExhaustionMode, GamePhase, RulesetConfig};
use rayon::prelude::*;

#[derive(Debug, Clone, Copy)]
pub enum SeatAgent<'a> {
    Heuristic(AiDifficulty),
    AlphaZero { net: &'a FastNet, sims: usize },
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

/// Plays `games` seat-rotated matches in parallel across all CPU cores!
pub fn run_arena_match(
    label: &str,
    agents: &[SeatAgent<'_>],
    target_points: i16,
    ruleset: &RulesetConfig,
    games: usize,
) -> ArenaMatchResult {
    let n = agents.len();
    let results: Vec<(Vec<f32>, u32, bool, f32, u32, u32, u32)> = (0..games)
        .into_par_iter()
        .map(|g| {
            let seed = format!("arena-{label}-{n}p-T{target_points}-{g}");
            let mut state = create_game(&seed, n, target_points, ruleset.clone(), None);
            let mut rng = hash_seed(&format!("play:{seed}"));
            let rot = g % n;

            let mut steps = 0usize;
            while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 3500 {
                let actor = get_acting_player_index(&state).unwrap() as usize;
                let orig_agent_idx = (actor + rot) % n;
                let action = match agents[orig_agent_idx] {
                    SeatAgent::Heuristic(diff) => choose_ai_action(&state, diff, &mut rng),
                    SeatAgent::AlphaZero { net, sims } => {
                        let mcts_cfg = MctsConfig {
                            simulations: sims,
                            c_puct: 1.4,
                            dirichlet_alpha: 0.35,
                            dirichlet_eps: 0.0,
                            temperature: 0.0,
                        };
                        run_mcts(&state, net, &mcts_cfg, &mut rng).chosen_action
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
        "\n=== Stage 2 AlphaZero Balance Telemetry ({sims} MCTS sims, {games_per_cell} games/cell) ==="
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
                let agents = vec![SeatAgent::AlphaZero { net, sims }; p];
                let res = run_arena_match(
                    &format!("sw-{mode_name}"),
                    &agents,
                    target,
                    ruleset,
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
