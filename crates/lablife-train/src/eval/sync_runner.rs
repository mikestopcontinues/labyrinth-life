use super::accumulator::ArenaMatchAccumulator;
use super::tracker::{ArenaGameInit, MAX_ARENA_STEPS, init_arena_game};
use super::types::{ArenaMatchResult, SeatAgent, SingleGameStats};
use anyhow::{Result, anyhow};
use lablife_ai::heuristic::choose_ai_action;
use lablife_ai::mcts::run_mcts_with_session;
use lablife_rules::engine::get_acting_player_index;
use lablife_rules::types::{GamePhase, Power, RulesetConfig};
use rayon::prelude::*;

/// Plays `games` seat-rotated matches in parallel across all CPU cores (optionally on a custom power subset).
/// When `label` starts with `"crn"`, uses Common Random Numbers (`crn-{n}p-g{g}`) so every ruleset shares
/// identical deck shuffles and opening hands.
pub fn run_arena_match(
    label: &str,
    agents: &[SeatAgent<'_>],
    target_points: i16,
    ruleset: &RulesetConfig,
    power_subset: Option<&[Power]>,
    games: usize,
) -> Result<ArenaMatchResult> {
    let n = agents.len();
    let results: Vec<SingleGameStats> = (0..games)
        .into_par_iter()
        .map(|g| -> Result<SingleGameStats> {
            let ArenaGameInit {
                mut state,
                mut rng,
                mut sessions,
                mut tracker,
            } = init_arena_game(
                label,
                n,
                target_points,
                ruleset,
                power_subset,
                None,
                g,
                None,
                true,
            )?;

            let mut steps = 0usize;
            while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < MAX_ARENA_STEPS {
                let actor = get_acting_player_index(&state)
                    .ok_or_else(|| anyhow!("missing acting player in active arena phase"))?
                    as usize;
                let (team, orig_agent_idx) = tracker.team_and_agent(&state, actor);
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
                        tracker.record_search_result(&state, team, &cfg, &sr);
                        sr.chosen_action
                    }
                };
                tracker.apply_step(&mut state, &mut sessions, actor, action)?;
                steps += 1;
            }
            Ok(tracker.finalize(&state))
        })
        .collect::<Result<_>>()?;

    let mut acc = ArenaMatchAccumulator::new(n);
    for r in &results {
        acc.push(r);
    }
    Ok(acc.finalize())
}
