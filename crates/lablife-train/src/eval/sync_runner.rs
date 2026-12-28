use super::accumulator::ArenaMatchAccumulator;
use super::types::{ArenaMatchResult, SeatAgent, SingleGameStats};
use crate::selfplay::build_subset_deck;
use lablife_ai::heuristic::choose_ai_action;
use lablife_ai::mcts::{MctsSession, run_mcts_with_session};
use lablife_core::hash_seed;
use lablife_rules::engine::{
    apply_action, apply_action_mut, create_game, get_acting_player_index, get_legal_actions,
};
use lablife_rules::types::{GameAction, GamePhase, Power, RulesetConfig};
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
) -> ArenaMatchResult {
    let n = agents.len();
    let use_crn = label.starts_with("crn");
    let results: Vec<SingleGameStats> = (0..games)
        .into_par_iter()
        .map(|g| {
            let seed = if use_crn {
                format!("crn-{n}p-g{g}")
            } else {
                format!("arena-{label}-{n}p-T{target_points}-{g}")
            };
            let prebuilt = power_subset.map(|sub| build_subset_deck(&seed, sub));
            let mut state = create_game(&seed, n, target_points, ruleset.clone(), prebuilt)
                .expect("valid arena game config");
            let mut rng = hash_seed(&format!("play:{seed}:g{g}"));
            let rot = g % n;
            let mut sessions: Vec<MctsSession> =
                (0..state.players.len()).map(|_| MctsSession::new()).collect();

            let mut steps = 0usize;
            let mut lead_changes = 0u32;
            let mut late_lead_changes = 0u32;
            let mut last_sole_leader: Option<usize> = None;
            let mut last_late_leader: Option<usize> = None;
            let late_threshold = ((target_points as f32) * 0.35).ceil().max(1.0) as i16;
            let mut turn_scores_history: Vec<(u32, Vec<i16>)> = Vec::with_capacity(80);
            let mut last_recorded_turn = 0u32;

            let mut entropy_sum = 0.0f32;
            let mut entropy_cnt = 0u32;
            let mut kl_sum = 0.0f32;
            let mut overthrow_sum = 0u32;
            let mut q_spread_sum = 0.0f32;
            let mut search_cnt = 0u32;
            let mut midgame_preds: Vec<(usize, f32)> = Vec::new();
            let mut last_brier_turn = 0u32;
            let mut power_pair_wins = [[0u32; 16]; 16];
            let mut forced_power_fizzles = [0u32; 16];
            let mut last_choose_other_was_live = false;
            let constructive = 0u32;
            let dual_purpose = 0u32;
            let pure_grief = 0u32;
            let spatial_classified = 0u32;

            while !matches!(state.phase, GamePhase::GameOver { .. }) && steps < 3500 {
                let actor = get_acting_player_index(&state).expect("acting player") as usize;
                let team = lablife_rules::engine::team_id(&state, actor as u8) as usize;
                let orig_agent_idx = (team + rot) % n;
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
                            if cfg.simulations > 0 {
                                kl_sum += sr.kl_policy_prior;
                                if sr.prior_top1_overthrown {
                                    overthrow_sum += 1;
                                }
                                q_spread_sum += sr.q_spread;
                                search_cnt += 1;
                            }
                        }
                        if sr.visit_policy.len() >= 2
                            && state.turn >= 6
                            && state.turn <= 42
                            && (state.turn - 6).is_multiple_of(n as u32 + 1)
                            && state.turn != last_brier_turn
                            && midgame_preds.len() < 12
                        {
                            last_brier_turn = state.turn;
                            let pred = if state.is_twin_explorers {
                                sr.root_value[0] + sr.root_value[2]
                            } else {
                                sr.root_value[0]
                            };
                            midgame_preds.push((team, pred));
                        }
                        sr.chosen_action
                    }
                };

                // Record Bradley-Terry power pair choices & involuntary fizzle tracking
                if let GamePhase::ChoosePower {
                    played_card_id,
                    ref luck_chain,
                    ..
                } = state.phase
                {
                    if let GameAction::ChoosePower { power } = action {
                        let ps = state.card(played_card_id).powers;
                        let other = if ps[0] == power { ps[1] } else { ps[0] };
                        if luck_chain.is_none() {
                            power_pair_wins[power.index()][other.index()] += 1;
                        }
                        last_choose_other_was_live =
                            apply_action(&state, GameAction::ChoosePower { power: other })
                                .is_ok_and(|alt| {
                                    let la = get_legal_actions(&alt, 2);
                                    !(la.len() == 1 && matches!(la[0], GameAction::PowerFizzle))
                                });
                    } else {
                        last_choose_other_was_live = false;
                    }
                } else if let GamePhase::ResolvePower { ref pending, .. } = state.phase {
                    if matches!(action, GameAction::PowerFizzle)
                        && (pending.chain_sources.len() > 1 || !last_choose_other_was_live)
                    {
                        forced_power_fizzles[pending.power.index()] += 1;
                    }
                    last_choose_other_was_live = false;
                } else {
                    last_choose_other_was_live = false;
                }
                let prev_meta = lablife_ai::mcts::SessionPrevMeta::capture(&state);
                apply_action_mut(&mut state, action).expect("arena action legal");
                sessions[actor].advance_after_action_meta(prev_meta, action, &state);
                for (si, sess) in sessions.iter_mut().enumerate() {
                    if si != actor {
                        sess.clear();
                    }
                }

                let cur_team_scs: Vec<i16> = (0..n)
                    .map(|i| lablife_rules::engine::effective_team_score(&state, i as u8))
                    .collect();
                if state.turn > last_recorded_turn {
                    last_recorded_turn = state.turn;
                    turn_scores_history.push((state.turn, cur_team_scs.clone()));
                }

                // Track sole-leader changes (both all-game and late-game >= 35% target!)
                let max_sc = cur_team_scs.iter().copied().max().unwrap_or(0);
                if max_sc > 0 {
                    let leaders: Vec<usize> = cur_team_scs
                        .iter()
                        .enumerate()
                        .filter(|&(_, &sc)| sc == max_sc)
                        .map(|(i, _)| i)
                        .collect();
                    if leaders.len() == 1 {
                        let sole = Some(leaders[0]);
                        if last_sole_leader.is_some() && last_sole_leader != sole {
                            lead_changes += 1;
                        }
                        last_sole_leader = sole;
                        if max_sc >= late_threshold {
                            if last_late_leader.is_some() && last_late_leader != sole {
                                late_lead_changes += 1;
                            }
                            last_late_leader = sole;
                        }
                    }
                }
                steps += 1;
            }

            let mut wins = vec![0.0f32; n];
            let mut phys_wins = vec![0.0f32; n];
            let mut is_draw = true;
            if let GamePhase::GameOver { winner_ids, .. } = &state.phase
                && !winner_ids.is_empty()
            {
                is_draw = false;
                let share = 1.0 / (winner_ids.len() as f32);
                for &wid in winner_ids {
                    let seat = lablife_rules::engine::team_id(&state, wid) as usize;
                    phys_wins[seat] += share;
                    let orig = (seat + rot) % n;
                    wins[orig] += share;
                }
            }

            let final_team_scs: Vec<i16> = (0..n)
                .map(|i| lablife_rules::engine::effective_team_score(&state, i as u8))
                .collect();
            let mut rank_scores = vec![0.0f32; n];
            if n > 1 {
                let mut scores_by_seat: Vec<(usize, i16, bool)> = final_team_scs
                    .iter()
                    .enumerate()
                    .map(|(i, &sc)| (i, sc, phys_wins[i] > 0.0))
                    .collect();
                scores_by_seat.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)));
                let mut idx = 0usize;
                while idx < n {
                    let mut end = idx + 1;
                    while end < n
                        && scores_by_seat[end].2 == scores_by_seat[idx].2
                        && scores_by_seat[end].1 == scores_by_seat[idx].1
                    {
                        end += 1;
                    }
                    let avg_pos = ((idx + end - 1) as f32) * 0.5;
                    let r_score = 1.0 - (avg_pos / ((n - 1) as f32));
                    for &(seat, _, _) in &scores_by_seat[idx..end] {
                        let orig = (seat + rot) % n;
                        rank_scores[orig] = r_score;
                    }
                    idx = end;
                }
            }

            // 2nd-half close tension & midpoint leader conversion
            let mut close_tension_2nd = 0.0f32;
            let mut mid_leader_won = 0.0f32;
            let mut has_mid = false;
            if turn_scores_history.len() >= 4 {
                let mid_i = turn_scores_history.len() / 2;
                let half_slice = &turn_scores_history[mid_i..];
                let mp = state.ruleset.match_points.max(1);
                let mut close_cnt = 0u32;
                for (_, scs) in half_slice {
                    let mut s_sorted = scs.clone();
                    s_sorted.sort_by(|a, b| b.cmp(a));
                    if s_sorted.len() >= 2 && (s_sorted[0] - s_sorted[1]) <= mp {
                        close_cnt += 1;
                    }
                }
                close_tension_2nd = (close_cnt as f32) / (half_slice.len() as f32);

                let mid_scs = &turn_scores_history[mid_i].1;
                let mid_max = *mid_scs.iter().max().unwrap_or(&0);
                if mid_max > 0 && !is_draw {
                    let mid_tied = mid_scs.iter().filter(|&&sc| sc == mid_max).count() as f32;
                    has_mid = true;
                    for (seat, &sc) in mid_scs.iter().enumerate() {
                        if sc == mid_max && phys_wins[seat] > 0.0 {
                            mid_leader_won += phys_wins[seat] / mid_tied;
                        }
                    }
                }
            }

            let mut brier_sum = 0.0f32;
            let mut brier_cnt = 0u32;
            for (seat, pred) in midgame_preds {
                let actual = phys_wins[seat];
                let err = pred - actual;
                brier_sum += err * err;
                brier_cnt += 1;
            }

            let mut sorted_final = final_team_scs.clone();
            sorted_final.sort_by(|a, b| b.cmp(a));
            let max_s = sorted_final.first().copied().unwrap_or(0);
            let second_s = sorted_final.get(1).copied().unwrap_or(max_s);
            let min_s = sorted_final.last().copied().unwrap_or(0);
            let runner_up_margin = ((max_s - second_s) as f32) / (target_points.max(1) as f32);

            let mut norm_scores = vec![0.0f32; n];
            let inv_target = 1.0 / (target_points.max(1) as f32);
            for (seat, &sc) in final_team_scs.iter().enumerate() {
                let orig = (seat + rot) % n;
                norm_scores[orig] = (sc as f32) * inv_target;
            }

            SingleGameStats {
                wins,
                phys_wins,
                rank_scores,
                norm_scores,
                turns: state.turn,
                sd: state.telemetry.sudden_death_triggered,
                is_draw,
                spread: (max_s - min_s) as f32,
                runner_up_margin,
                dead_ends: state.telemetry.dead_ends,
                voids: state.telemetry.voids,
                sabotage: state.telemetry.sabotage_powers,
                lead_changes,
                late_lead_changes,
                close_tension_2nd,
                mid_leader_won,
                has_mid,
                avg_ent: if entropy_cnt > 0 {
                    entropy_sum / entropy_cnt as f32
                } else {
                    0.0
                },
                avg_kl: if search_cnt > 0 {
                    kl_sum / search_cnt as f32
                } else {
                    0.0
                },
                overthrow_rate: if search_cnt > 0 {
                    overthrow_sum as f32 / search_cnt as f32
                } else {
                    0.0
                },
                avg_q_spread: if search_cnt > 0 {
                    q_spread_sum / search_cnt as f32
                } else {
                    0.0
                },
                brier_sum,
                brier_cnt,
                sanc_self: state.telemetry.sanctuary_self_uses,
                sanc_perim: state.telemetry.sanctuary_perimeter_uses,
                void_swaps: state.telemetry.void_goal_swaps,
                void_keeps: state.telemetry.void_goal_keeps,
                voluntary_voids_live: state.telemetry.voluntary_voids_live_goal,
                dead_end_dodges: state.telemetry.dead_end_dodges,
                total_move_turns: state.telemetry.total_move_turns,
                endowment_loss_turns: state.telemetry.endowment_loss_turns,
                unclamped_punished_turns: state.telemetry.unclamped_punished_turns,
                scoring_turns: state.telemetry.scoring_turns,
                total_player_turns: state.telemetry.total_player_turns,
                command_damage_pts: state.telemetry.command_damage_pts,
                self_move_gain_pts: state.telemetry.self_move_gain_pts,
                constructive,
                dual_purpose,
                pure_grief,
                spatial_classified,
                power_usage: state.telemetry.power_usage,
                power_fizzles: state.telemetry.power_fizzles,
                forced_power_fizzles,
                power_offered: state.telemetry.power_offered,
                power_chosen: state.telemetry.power_chosen,
                hand_turns_held: state.telemetry.hand_turns_held,
                hand_cards_played: state.telemetry.hand_cards_played,
                power_pair_wins,
            }
        })
        .collect();

    let mut acc = ArenaMatchAccumulator::new(n);
    for r in &results {
        acc.push(r);
    }
    acc.finalize()
}
