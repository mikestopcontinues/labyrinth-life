use super::types::SingleGameStats;
use crate::selfplay::build_subset_deck;
use anyhow::{Result, anyhow};
use lablife_ai::mcts::{MctsConfig, MctsSession, SearchResult, SessionPrevMeta};
use lablife_core::hash_seed;
use lablife_rules::engine::{apply_action, apply_action_mut, create_game, get_legal_actions};
use lablife_rules::types::{
    CardDef, GameAction, GameOverReason, GamePhase, GameState, Power, RulesetSpec,
};
use std::sync::Arc;

pub(super) const MAX_ARENA_STEPS: usize = 3500;

pub(super) struct ArenaGameInit {
    pub state: GameState,
    pub rng: u32,
    pub sessions: Vec<MctsSession>,
    pub tracker: ArenaGameTracker,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn init_arena_game(
    label: &str,
    n: usize,
    target_points: i16,
    ruleset: &RulesetSpec,
    power_subset: Option<&[Power]>,
    cached_deck: Option<Arc<[CardDef]>>,
    g: usize,
    deal_idx_override: Option<usize>,
    collect_full_telemetry: bool,
) -> Result<ArenaGameInit> {
    let use_crn = label.starts_with("crn");
    let deal_idx = deal_idx_override.unwrap_or(g);
    let seed = if use_crn {
        format!("crn-{n}p-g{deal_idx}")
    } else {
        format!("arena-{label}-{n}p-T{target_points}-{deal_idx}")
    };
    let prebuilt = match cached_deck {
        Some(deck) => Some(deck),
        None => power_subset
            .map(|sub| build_subset_deck(&seed, sub))
            .transpose()?,
    };
    let state = create_game(&seed, n, target_points, *ruleset, prebuilt)
        .map_err(|e| anyhow!("create arena game `{seed}`: {e}"))?;
    let seat_n = state.players.len();
    let rng = hash_seed(&format!("play:{seed}:g{g}"));
    let rot = g % n;
    let sessions: Vec<MctsSession> = (0..seat_n).map(|_| MctsSession::new()).collect();
    let tracker = ArenaGameTracker::new(n, seat_n, rot, target_points, collect_full_telemetry);
    Ok(ArenaGameInit {
        state,
        rng,
        sessions,
        tracker,
    })
}

/// Shared pure per-game telemetry, Brier, power-pair, and scoring tracker driving both
/// `sync_runner` (CPU) and `async_runner` (GPU fiber) so their statistics stay bit-identical.
pub(super) struct ArenaGameTracker {
    n: usize,
    seat_n: usize,
    rot: usize,
    target_points: i16,
    collect_full_telemetry: bool,
    late_threshold: i16,
    lead_changes: u32,
    late_lead_changes: u32,
    last_sole_leader: Option<usize>,
    last_late_leader: Option<usize>,
    turn_scores_history: Vec<(u32, Vec<i16>)>,
    last_recorded_turn: u32,
    entropy_sum: f32,
    entropy_cnt: u32,
    kl_sum: f32,
    overthrow_sum: u32,
    q_spread_sum: f32,
    search_cnt: u32,
    midgame_preds: Vec<(usize, f32)>,
    last_brier_turn: u32,
    power_pair_wins: [[u32; 16]; 16],
    forced_power_fizzles: [u32; 16],
    pick_goal_from_hand_actions: u32,
    last_choose_other_was_live: bool,
}

impl ArenaGameTracker {
    pub(super) fn new(
        n: usize,
        seat_n: usize,
        rot: usize,
        target_points: i16,
        collect_full_telemetry: bool,
    ) -> Self {
        Self {
            n,
            seat_n,
            rot,
            target_points,
            collect_full_telemetry,
            late_threshold: ((target_points as f32) * 0.35).ceil().max(1.0) as i16,
            lead_changes: 0,
            late_lead_changes: 0,
            last_sole_leader: None,
            last_late_leader: None,
            turn_scores_history: Vec::with_capacity(if collect_full_telemetry { 80 } else { 0 }),
            last_recorded_turn: 0,
            entropy_sum: 0.0,
            entropy_cnt: 0,
            kl_sum: 0.0,
            overthrow_sum: 0,
            q_spread_sum: 0.0,
            search_cnt: 0,
            midgame_preds: Vec::new(),
            last_brier_turn: 0,
            power_pair_wins: [[0u32; 16]; 16],
            forced_power_fizzles: [0u32; 16],
            pick_goal_from_hand_actions: 0,
            last_choose_other_was_live: false,
        }
    }

    #[inline]
    pub(super) fn team_and_agent(&self, _state: &GameState, actor: usize) -> (usize, usize) {
        (actor, (actor + self.rot) % self.n)
    }

    pub(super) fn record_search_result(
        &mut self,
        state: &GameState,
        team: usize,
        cfg: &MctsConfig,
        sr: &SearchResult,
    ) {
        if !self.collect_full_telemetry {
            return;
        }
        if sr.visit_policy.len() >= 2 {
            let h: f32 = sr
                .visit_policy
                .iter()
                .filter(|&&p| p > 1e-6)
                .map(|&p| -p * p.ln())
                .sum();
            self.entropy_sum += h / (sr.visit_policy.len() as f32).ln().max(1e-6);
            self.entropy_cnt += 1;
            if cfg.simulations() > 0 {
                self.kl_sum += sr.kl_policy_prior;
                if sr.prior_top1_overthrown {
                    self.overthrow_sum += 1;
                }
                self.q_spread_sum += sr.q_spread;
                self.search_cnt += 1;
            }
        }
        // Sample on the physical-seat cadence (`seat_n + 1` is coprime to `seat_n`), rotating
        // evenly across every explorer seat — including both twins in 2P TwinExplorers.
        if sr.visit_policy.len() >= 2
            && state.turn >= 6
            && state.turn <= 42
            && (state.turn - 6).is_multiple_of(self.seat_n as u32 + 1)
            && state.turn != self.last_brier_turn
            && self.midgame_preds.len() < 12
        {
            self.last_brier_turn = state.turn;
            let pred = sr.root_value[0];
            self.midgame_preds.push((team, pred));
        }
    }

    pub(super) fn apply_step(
        &mut self,
        state: &mut GameState,
        sessions: &mut [MctsSession],
        actor: usize,
        action: GameAction,
    ) -> Result<()> {
        if self.collect_full_telemetry {
            if matches!(action, GameAction::PickGoalFromHand { .. }) {
                self.pick_goal_from_hand_actions += 1;
            }
            if let GamePhase::ChoosePower {
                played_card_id,
                ref side_hustle_chain,
                ..
            } = state.phase
            {
                if let GameAction::ChoosePower { power } = action {
                    let ps = state.card(played_card_id).powers;
                    let other = if ps[0] == power { ps[1] } else { ps[0] };
                    if side_hustle_chain.is_none() {
                        self.power_pair_wins[power.index()][other.index()] += 1;
                    }
                    self.last_choose_other_was_live =
                        apply_action(state, GameAction::ChoosePower { power: other }).is_ok_and(
                            |alt| {
                                let la = get_legal_actions(&alt, 2);
                                !(la.len() == 1 && matches!(la[0], GameAction::PowerFizzle))
                            },
                        );
                } else {
                    self.last_choose_other_was_live = false;
                }
            } else if let GamePhase::ResolvePower { ref pending, .. } = state.phase {
                if matches!(action, GameAction::PowerFizzle)
                    && (pending.chain_sources.len() > 1 || !self.last_choose_other_was_live)
                {
                    self.forced_power_fizzles[pending.power.index()] += 1;
                }
                self.last_choose_other_was_live = false;
            } else {
                self.last_choose_other_was_live = false;
            }
        }

        let prev_meta = SessionPrevMeta::capture(state);
        apply_action_mut(state, action).map_err(|e| anyhow!("arena action illegal: {e}"))?;
        sessions[actor].advance_after_action_meta(prev_meta, action, state);
        for (si, sess) in sessions.iter_mut().enumerate() {
            if si != actor {
                sess.clear();
            }
        }

        if self.collect_full_telemetry {
            let cur_team_scs: Vec<i16> = state.players.iter().map(|p| p.score).collect();
            if state.turn > self.last_recorded_turn {
                self.last_recorded_turn = state.turn;
                self.turn_scores_history
                    .push((state.turn, cur_team_scs.clone()));
            }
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
                    if self.last_sole_leader.is_some() && self.last_sole_leader != sole {
                        self.lead_changes += 1;
                    }
                    self.last_sole_leader = sole;
                    if max_sc >= self.late_threshold {
                        if self.last_late_leader.is_some() && self.last_late_leader != sole {
                            self.late_lead_changes += 1;
                        }
                        self.last_late_leader = sole;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn finalize(self, state: &GameState) -> SingleGameStats {
        let n = self.n;
        let rot = self.rot;

        let mut wins = vec![0.0f32; n];
        let mut phys_wins = vec![0.0f32; n];
        let mut is_draw = true;
        if let GamePhase::GameOver { winner_ids, .. } = &state.phase
            && !winner_ids.is_empty()
        {
            is_draw = false;
            let share = 1.0 / (winner_ids.len() as f32);
            for &wid in winner_ids {
                let seat = wid as usize;
                phys_wins[seat] += share;
                wins[(seat + rot) % n] += share;
            }
        }

        let final_team_scs: Vec<i16> = state.players.iter().map(|p| p.score).collect();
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
                    rank_scores[(seat + rot) % n] = r_score;
                }
                idx = end;
            }
        }

        let mut close_tension_2nd = 0.0f32;
        let mut mid_leader_won = 0.0f32;
        let mut has_mid = false;
        if self.turn_scores_history.len() >= 4 {
            let mid_i = self.turn_scores_history.len() / 2;
            let half_slice = &self.turn_scores_history[mid_i..];
            let mp = lablife_core::MATCH_POINTS;
            let mut close_cnt = 0u32;
            for (_, scs) in half_slice {
                let mut s_sorted = scs.clone();
                s_sorted.sort_by(|a, b| b.cmp(a));
                if s_sorted.len() >= 2 && (s_sorted[0] - s_sorted[1]) <= mp {
                    close_cnt += 1;
                }
            }
            close_tension_2nd = (close_cnt as f32) / (half_slice.len() as f32);

            let mid_scs = &self.turn_scores_history[mid_i].1;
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
        for (seat, pred) in self.midgame_preds {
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
        let runner_up_margin = ((max_s - second_s) as f32) / (self.target_points.max(1) as f32);

        let mut norm_scores = vec![0.0f32; n];
        let inv_target = 1.0 / (self.target_points.max(1) as f32);
        for (seat, &sc) in final_team_scs.iter().enumerate() {
            norm_scores[(seat + rot) % n] = (sc as f32) * inv_target;
        }

        SingleGameStats {
            wins,
            phys_wins,
            rank_scores,
            norm_scores,
            turns: state.turn,
            sd: matches!(
                state.phase,
                GamePhase::GameOver {
                    reason: GameOverReason::DrawExhausted,
                    ..
                }
            ),
            is_draw,
            spread: (max_s - min_s) as f32,
            runner_up_margin,
            dead_ends: state.telemetry.dead_ends,
            voids: state.telemetry.voids,
            sabotage: state.telemetry.sabotage_powers,
            lead_changes: self.lead_changes,
            late_lead_changes: self.late_lead_changes,
            close_tension_2nd,
            mid_leader_won,
            has_mid,
            avg_ent: if self.entropy_cnt > 0 {
                self.entropy_sum / self.entropy_cnt as f32
            } else {
                0.0
            },
            avg_kl: if self.search_cnt > 0 {
                self.kl_sum / self.search_cnt as f32
            } else {
                0.0
            },
            overthrow_rate: if self.search_cnt > 0 {
                self.overthrow_sum as f32 / self.search_cnt as f32
            } else {
                0.0
            },
            avg_q_spread: if self.search_cnt > 0 {
                self.q_spread_sum / self.search_cnt as f32
            } else {
                0.0
            },
            brier_sum,
            brier_cnt,
            sanc_self: state.telemetry.sanctuary_self_uses,
            sanc_perim: state.telemetry.sanctuary_perimeter_uses,
            sanc_card: state.telemetry.sanctuary_card_uses,
            charm_peeks: state.telemetry.charm_peeks,
            charm_swaps: state.telemetry.charm_swaps,
            pick_goal_from_hand_actions: self.pick_goal_from_hand_actions,
            chapter_pivots: state.telemetry.chapter_pivots,
            side_hustle_triggers: state.telemetry.side_hustle_triggers,
            greed_reinventions: state.telemetry.greed_reinventions,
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
            power_usage: state.telemetry.power_usage,
            power_fizzles: state.telemetry.power_fizzles,
            forced_power_fizzles: self.forced_power_fizzles,
            power_offered: state.telemetry.power_offered,
            power_chosen: state.telemetry.power_chosen,
            hand_turns_held: state.telemetry.hand_turns_held,
            hand_cards_played: state.telemetry.hand_cards_played,
            power_pair_wins: self.power_pair_wins,
        }
    }
}
