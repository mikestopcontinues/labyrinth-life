use crate::heuristic::{AiDifficulty, choose_ai_action};
use lablife_core::hash_seed;
use lablife_rules::engine::{
    apply_action_mut, create_game, get_acting_player_index, validate_invariants,
};
use lablife_rules::types::{CardDef, GameAction, GamePhase, GameState, Power, RulesetConfig};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulationReport {
    pub ruleset_id: String,
    pub total_games: usize,
    pub completed_games: usize,
    pub timed_out_games: usize,
    pub avg_turns: f64,
    pub min_turns: u32,
    pub max_turns: u32,
    pub p50_turns: u32,
    pub p90_turns: u32,
    pub avg_max_board_cards: f64,
    pub avg_winning_score: f64,
    pub avg_score_spread: f64,
    pub dead_ends_per_game: f64,
    pub voids_per_game: f64,
    pub sudden_deaths_per_game: f64,
    pub armageddons_per_game: f64,
    pub deadlocks_per_game: f64,
    pub draws_per_game: f64,
    pub win_rate_by_seat: Vec<f64>,
    pub power_usage: BTreeMap<Power, u32>,
    pub power_fizzles: BTreeMap<Power, u32>,
    pub invariant_violation_count: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn run_single_game_with_policy<F>(
    seed: &str,
    player_count: usize,
    target_points: i16,
    ruleset: &RulesetConfig,
    prebuilt_deck: Option<Arc<[CardDef]>>,
    max_steps: usize,
    check_invariants: bool,
    mut choose_action: F,
) -> Result<(GameState, usize, u16), lablife_rules::EngineError>
where
    F: FnMut(&GameState, usize, &mut u32) -> GameAction,
{
    let mut state = create_game(
        seed,
        player_count,
        target_points,
        ruleset.clone(),
        prebuilt_deck,
    )?;
    let mut rng_state = hash_seed(&format!("ai:{seed}"));
    let mut violations = 0usize;

    for _ in 0..max_steps {
        if matches!(state.phase, GamePhase::GameOver { .. }) {
            break;
        }
        if check_invariants && !validate_invariants(&state).is_empty() {
            violations += 1;
        }
        let Some(actor_id) = get_acting_player_index(&state) else {
            break;
        };
        let action = choose_action(&state, actor_id as usize, &mut rng_state);
        apply_action_mut(&mut state, action)?;
    }

    if check_invariants && !validate_invariants(&state).is_empty() {
        violations += 1;
    }

    let max_board = state.telemetry.max_board_cards;
    Ok((state, violations, max_board))
}

#[allow(clippy::too_many_arguments)]
pub fn run_simulation_with_policy<F>(
    ruleset_id: &str,
    seed_prefix: &str,
    games: usize,
    player_count: usize,
    target_points: i16,
    ruleset: &RulesetConfig,
    prebuilt_decks: Option<&[Arc<[CardDef]>]>,
    max_steps_per_game: usize,
    check_invariants: bool,
    mut choose_action: F,
) -> Result<SimulationReport, lablife_rules::EngineError>
where
    F: FnMut(&GameState, usize, &mut u32) -> GameAction,
{
    let mut turns_list: Vec<u32> = Vec::with_capacity(games);
    let mut max_board_sum = 0.0f64;
    let mut win_score_sum = 0.0f64;
    let mut spread_sum = 0.0f64;
    let mut dead_ends = 0u64;
    let mut voids = 0u64;
    let mut sudden_deaths = 0u64;
    let mut armageddons = 0u64;
    let mut deadlocks = 0u64;
    let mut draws = 0u64;
    let mut violations = 0usize;
    let mut seat_wins = vec![0.0f64; player_count];
    let mut power_usage = [0u32; 16];
    let mut power_fizzles = [0u32; 16];
    let mut completed = 0usize;

    for g in 0..games {
        let seed = format!("{seed_prefix}-{}", g + 1);
        let deck = prebuilt_decks.and_then(|d| d.get(g).cloned());
        let (final_state, v, max_b) = run_single_game_with_policy(
            &seed,
            player_count,
            target_points,
            ruleset,
            deck,
            max_steps_per_game,
            check_invariants,
            &mut choose_action,
        )?;
        violations += v;
        max_board_sum += max_b as f64;
        dead_ends += final_state.telemetry.dead_ends as u64;
        voids += final_state.telemetry.voids as u64;
        if final_state.telemetry.sudden_death_triggered {
            sudden_deaths += 1;
        }
        armageddons += final_state.telemetry.armageddons as u64;
        if final_state.telemetry.deadlock_tie {
            deadlocks += 1;
        }
        for i in 0..16 {
            power_usage[i] += final_state.telemetry.power_usage[i];
            power_fizzles[i] += final_state.telemetry.power_fizzles[i];
        }

        if let GamePhase::GameOver { winner_ids, .. } = &final_state.phase {
            completed += 1;
            turns_list.push(final_state.turn);
            let max_s = final_state
                .players
                .iter()
                .map(|p| p.score)
                .max()
                .unwrap_or(0);
            let min_s = final_state
                .players
                .iter()
                .map(|p| p.score)
                .min()
                .unwrap_or(0);
            win_score_sum += max_s as f64;
            spread_sum += (max_s - min_s) as f64;

            if winner_ids.is_empty() {
                draws += 1;
            } else {
                let share = 1.0 / (winner_ids.len() as f64);
                for &wid in winner_ids {
                    let slot = lablife_rules::engine::team_id(&final_state, wid) as usize;
                    if slot < seat_wins.len() {
                        seat_wins[slot] += share;
                    }
                }
            }
        }
    }

    turns_list.sort_unstable();
    let pct = |p: f64| -> u32 {
        if turns_list.is_empty() {
            return 0;
        }
        let idx =
            ((p * ((turns_list.len() - 1) as f64)).floor() as usize).min(turns_list.len() - 1);
        turns_list[idx]
    };

    let denom_c = completed.max(1) as f64;
    let denom_g = games.max(1) as f64;
    let avg_turns = if turns_list.is_empty() {
        0.0
    } else {
        turns_list.iter().map(|&t| t as f64).sum::<f64>() / denom_c
    };

    let mut pu_map = BTreeMap::new();
    let mut pf_map = BTreeMap::new();
    for p in Power::ALL {
        pu_map.insert(p, power_usage[p.index()]);
        pf_map.insert(p, power_fizzles[p.index()]);
    }

    Ok(SimulationReport {
        ruleset_id: ruleset_id.to_string(),
        total_games: games,
        completed_games: completed,
        timed_out_games: games - completed,
        avg_turns,
        min_turns: *turns_list.first().unwrap_or(&0),
        max_turns: *turns_list.last().unwrap_or(&0),
        p50_turns: pct(0.5),
        p90_turns: pct(0.9),
        avg_max_board_cards: max_board_sum / denom_g,
        avg_winning_score: win_score_sum / denom_c,
        avg_score_spread: spread_sum / denom_c,
        dead_ends_per_game: (dead_ends as f64) / denom_g,
        voids_per_game: (voids as f64) / denom_g,
        sudden_deaths_per_game: (sudden_deaths as f64) / denom_g,
        armageddons_per_game: (armageddons as f64) / denom_g,
        deadlocks_per_game: (deadlocks as f64) / denom_g,
        draws_per_game: (draws as f64) / denom_g,
        win_rate_by_seat: seat_wins.into_iter().map(|w| w / denom_c).collect(),
        power_usage: pu_map,
        power_fizzles: pf_map,
        invariant_violation_count: violations,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn run_heuristic_simulation(
    ruleset_id: &str,
    seed_prefix: &str,
    games: usize,
    difficulties: &[AiDifficulty],
    target_points: i16,
    ruleset: &RulesetConfig,
    prebuilt_decks: Option<&[Arc<[CardDef]>]>,
    max_steps_per_game: usize,
    check_invariants: bool,
) -> Result<SimulationReport, lablife_rules::EngineError> {
    run_simulation_with_policy(
        ruleset_id,
        seed_prefix,
        games,
        difficulties.len(),
        target_points,
        ruleset,
        prebuilt_decks,
        max_steps_per_game,
        check_invariants,
        |state, actor, rng| {
            let slot = lablife_rules::engine::team_id(state, actor as u8) as usize;
            choose_ai_action(state, difficulties[slot % difficulties.len()], rng)
        },
    )
}
