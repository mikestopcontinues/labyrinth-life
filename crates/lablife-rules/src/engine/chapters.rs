use super::{shares_power_with_goal, turn_flow};
use crate::types::{CardId, ChaptersMode, GamePhase, GameState, GoalSwapResume, PlayerId};
use lablife_core::shuffle_with_rng;

/// Records a pending one-way Chapter milestone pivot for `player_id` whenever their score crosses
/// the next proportional threshold (including on opponent-turn `Command` moves!).
#[inline]
pub(super) fn mark_pending_chapter_pivot(state: &mut GameState, player_id: PlayerId) {
    if state.ruleset.chapters == ChaptersMode::Off {
        return;
    }
    let target_pts = state.effective_target_points();
    let (thresholds, n_thresh) = state.ruleset.chapters.thresholds(target_pts);
    if n_thresh == 0 {
        return;
    }
    let p = &state.players[player_id as usize];
    if p.score < target_pts
        && p.chapters_completed < n_thresh
        && p.score >= thresholds[p.chapters_completed as usize]
    {
        state.pending_chapter_pivots |= 1u8 << player_id;
    }
}

fn count_board_goal_matches(state: &GameState, player_idx: usize) -> u32 {
    let p = &state.players[player_idx];
    state
        .board
        .values()
        .filter(|placed| shares_power_with_goal(state, p, placed.card_id))
        .count() as u32
}

fn record_chapter_pivot_match_telemetry(
    state: &mut GameState,
    player_idx: usize,
    old_matches: u32,
) {
    let new_matches = count_board_goal_matches(state, player_idx);
    state.telemetry.chapter_pivot_match_sum += new_matches;
    state.telemetry.chapter_pivot_match_sq_sum += new_matches * new_matches;
    state.telemetry.chapter_pivot_delta_abs_sum += new_matches.abs_diff(old_matches);
}

/// Drains pending Chapter pivots (checking the active player first, then all other seats so
/// opponent-turn `Command` score crossings never bypass a pivot!). Returns `true` if an
/// interactive `SelectSwappedGoal` phase was entered.
pub(super) fn try_start_next_chapter_pivot(state: &mut GameState) -> bool {
    if state.ruleset.chapters == ChaptersMode::Off {
        state.pending_chapter_pivots = 0;
        return false;
    }
    let n = state.players.len();
    let target_pts = state.effective_target_points();
    let (thresholds, n_thresh) = state.ruleset.chapters.thresholds(target_pts);
    if n_thresh == 0 {
        state.pending_chapter_pivots = 0;
        return false;
    }

    mark_pending_chapter_pivot(state, state.active_player_index);
    if state.pending_chapter_pivots == 0 {
        return false;
    }

    let start = state.active_player_index as usize;
    for offset in 0..n {
        let pid = ((start + offset) % n) as PlayerId;
        let bit = 1u8 << pid;
        if (state.pending_chapter_pivots & bit) == 0 {
            continue;
        }
        state.pending_chapter_pivots &= !bit;

        let p_idx = pid as usize;
        let score = state.players[p_idx].score;
        let completed = state.players[p_idx].chapters_completed;
        if score >= target_pts || completed >= n_thresh || score < thresholds[completed as usize] {
            continue;
        }

        let mut new_completed = completed + 1;
        while new_completed < n_thresh && score >= thresholds[new_completed as usize] {
            new_completed += 1;
        }

        if state.draw_pile.len() < 2 && !state.discard_pile.is_empty() {
            let (shuffled, next_rng) = shuffle_with_rng(&state.discard_pile, state.rng_state);
            state.rng_state = next_rng;
            state.draw_pile.extend(shuffled);
            state.discard_pile.clear();
            state.telemetry.reshuffles += 1;
        }

        if state.draw_pile.len() >= 2 {
            state.players[p_idx].chapters_completed = new_completed;
            state.telemetry.chapter_pivots += 1;
            let c1 = state.draw_pile.remove(0);
            let c2 = state.draw_pile.remove(0);
            state.phase = GamePhase::SelectSwappedGoal {
                player_id: pid,
                candidates: vec![c1, c2],
                resume: GoalSwapResume::ChapterPivot,
            };
            return true;
        } else if let Some(c1) = state.draw_pile.first().copied() {
            state.players[p_idx].chapters_completed = new_completed;
            state.telemetry.chapter_pivots += 1;
            let old_matches = count_board_goal_matches(state, p_idx);
            state.draw_pile.remove(0);
            if let Some(old) = state.players[p_idx].goal_card_id {
                state.discard_pile.push(old);
            }
            state.players[p_idx].goal_card_id = Some(c1);
            record_chapter_pivot_match_telemetry(state, p_idx, old_matches);
        }
    }

    false
}

/// Resolves a player's `SelectSwappedGoal` choice during `GoalSwapResume::ChapterPivot`:
/// discards both the old Goal and the unchosen candidate (`1A`: unchosen -> discard pile),
/// records anti-Goodhart match-spread telemetry, and chains into any remaining queued pivots.
pub(super) fn resolve_chapter_pivot_choice(
    state: &mut GameState,
    player_id: PlayerId,
    chosen_card: CardId,
    unchosen_cards: Vec<CardId>,
) {
    let m_idx = player_id as usize;
    let old_matches = count_board_goal_matches(state, m_idx);
    if let Some(old) = state.players[m_idx].goal_card_id {
        state.discard_pile.push(old);
    }
    state.discard_pile.extend(unchosen_cards);
    state.players[m_idx].goal_card_id = Some(chosen_card);
    record_chapter_pivot_match_telemetry(state, m_idx, old_matches);

    if !try_start_next_chapter_pivot(state) {
        turn_flow::finish_advance_turn(state);
    }
}
