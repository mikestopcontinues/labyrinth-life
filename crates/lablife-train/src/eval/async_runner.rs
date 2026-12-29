use super::tracker::{ArenaGameInit, MAX_ARENA_STEPS, init_arena_game};
use super::types::{AsyncSeatAgent, SingleGameStats};
use crate::eval_dispatch::ArenaModelEvaluator;
use anyhow::{Result, anyhow};
use lablife_ai::heuristic::choose_ai_action;
use lablife_ai::mcts::run_mcts_with_session_async;
use lablife_rules::engine::get_acting_player_index;
use lablife_rules::types::{GamePhase, Power, RulesetConfig};

/// Async single-game runner driving cooperative GPU fibers (identical CRN seeding, rotation,
/// telemetry, and scoring logic to `run_arena_match`!).
pub async fn play_single_arena_game_async<E: ArenaModelEvaluator>(
    label: &str,
    agents: &[AsyncSeatAgent],
    eval: &E,
    target_points: i16,
    ruleset: &RulesetConfig,
    power_subset: Option<&[Power]>,
    g: usize,
) -> Result<SingleGameStats> {
    play_single_arena_game_async_ex(
        label,
        agents,
        eval,
        target_points,
        ruleset,
        power_subset,
        None,
        g,
        None,
        true,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn play_single_arena_game_async_ex<E: ArenaModelEvaluator>(
    label: &str,
    agents: &[AsyncSeatAgent],
    eval: &E,
    target_points: i16,
    ruleset: &RulesetConfig,
    power_subset: Option<&[Power]>,
    cached_deck: Option<std::sync::Arc<[lablife_rules::types::CardDef]>>,
    g: usize,
    deal_idx_override: Option<usize>,
    collect_full_telemetry: bool,
) -> Result<SingleGameStats> {
    let n = agents.len();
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
        cached_deck,
        g,
        deal_idx_override,
        collect_full_telemetry,
    )?;

    let mut steps = 0usize;
    while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < MAX_ARENA_STEPS {
        let actor = get_acting_player_index(&state)
            .ok_or_else(|| anyhow!("missing acting player in active async arena phase"))?
            as usize;
        let (team, orig_agent_idx) = tracker.team_and_agent(&state, actor);
        let action = match agents[orig_agent_idx] {
            AsyncSeatAgent::Heuristic(diff) => choose_ai_action(&state, diff, &mut rng),
            AsyncSeatAgent::AlphaZero(cfg) | AsyncSeatAgent::AlphaZeroModel(cfg, _) => {
                let sr = if let AsyncSeatAgent::AlphaZeroModel(_, model_id) = agents[orig_agent_idx]
                {
                    let m_eval = eval.for_model(model_id);
                    run_mcts_with_session_async(
                        &state,
                        &m_eval,
                        &cfg,
                        &mut rng,
                        Some(&mut sessions[actor]),
                    )
                    .await
                } else {
                    run_mcts_with_session_async(
                        &state,
                        eval,
                        &cfg,
                        &mut rng,
                        Some(&mut sessions[actor]),
                    )
                    .await
                };
                tracker.record_search_result(&state, team, &cfg, &sr);
                sr.chosen_action
            }
        };
        tracker.apply_step(&mut state, &mut sessions, actor, action)?;
        steps += 1;
    }

    Ok(tracker.finalize(&state))
}
