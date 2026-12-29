use crate::types::{GameState, PlayerId, TwoPlayerMode};

/// Returns the team index (`0` or `1` in Twin Explorers; otherwise the seat ID itself).
#[inline]
#[must_use]
pub fn team_id(state: &GameState, seat: PlayerId) -> PlayerId {
    if state.is_twin_explorers {
        seat % 2
    } else {
        seat
    }
}

/// Returns the teammate seat (`seat ^ 2`) in 4-seat Twin Explorers mode, or `None` in standard play.
#[inline]
#[must_use]
pub fn partner_seat(state: &GameState, seat: PlayerId) -> Option<PlayerId> {
    if state.is_twin_explorers {
        Some(seat ^ 2)
    } else {
        None
    }
}

/// True iff `a` and `b` are the same explorer or paired twins on the same team.
#[inline]
#[must_use]
pub fn is_teammate(state: &GameState, a: PlayerId, b: PlayerId) -> bool {
    a == b || (state.is_twin_explorers && (a % 2) == (b % 2))
}

/// Effective score evaluated against `effective_target_points()` for victory and ranking.
#[inline]
#[must_use]
pub fn effective_team_score(state: &GameState, seat: PlayerId) -> i16 {
    if !state.is_twin_explorers {
        return state.players[seat as usize].score;
    }
    let a = state.players[(seat % 2) as usize].score;
    let b = state.players[((seat % 2) + 2) as usize].score;
    match state.ruleset.two_player_mode {
        TwoPlayerMode::TwinExplorersMin => a.min(b),
        TwoPlayerMode::TwinExplorersSum => a.saturating_add(b),
        TwoPlayerMode::Standard => state.players[seat as usize].score,
    }
}

/// Per-explorer target used for proportional `ChaptersMode` milestones.
#[inline]
#[must_use]
pub fn effective_chapter_target_points(state: &GameState) -> i16 {
    let target = state.effective_target_points();
    if state.is_twin_explorers && state.ruleset.two_player_mode == TwoPlayerMode::TwinExplorersSum {
        (target + 1) / 2
    } else {
        target
    }
}

/// Returns all seats belonging to `seat`'s winning side (`[team, team + 2]` in Twin Explorers).
#[must_use]
pub fn winning_seats_for_seat(state: &GameState, seat: PlayerId) -> Vec<PlayerId> {
    if state.is_twin_explorers {
        let t = seat % 2;
        vec![t, t + 2]
    } else {
        vec![seat]
    }
}

/// Returns all leading seats (both seats of a leading team in Twin Explorers).
#[must_use]
pub fn get_leader_ids_for_state(state: &GameState) -> Vec<PlayerId> {
    if !state.is_twin_explorers {
        let best = state.players.iter().map(|p| p.score).max().unwrap_or(0);
        return state
            .players
            .iter()
            .filter(|p| p.score == best)
            .map(|p| p.id)
            .collect();
    }
    let score_pair = |team: usize| -> (i16, i16) {
        let a = state.players[team].score;
        let b = state.players[team + 2].score;
        match state.ruleset.two_player_mode {
            TwoPlayerMode::TwinExplorersMin => (a.min(b), a.max(b)),
            TwoPlayerMode::TwinExplorersSum | TwoPlayerMode::Standard => {
                (a.saturating_add(b), a.min(b))
            }
        }
    };
    let s0 = score_pair(0);
    let s1 = score_pair(1);
    match s0.cmp(&s1) {
        std::cmp::Ordering::Greater => vec![0, 2],
        std::cmp::Ordering::Less => vec![1, 3],
        std::cmp::Ordering::Equal => vec![0, 1, 2, 3],
    }
}

/// Records whether an explicit opponent-targeted sabotage (`Charm`/`Command`) targeted a current
/// leader vs. a non-leader (for anti-Goodhart `leader_sabotage_share` diagnostics).
pub(super) fn record_target_sabotage_telemetry(state: &mut GameState, target_player_id: PlayerId) {
    if is_teammate(state, state.active_player_index, target_player_id) {
        return;
    }
    let active = state.active_player_index;
    let best_opp = state
        .players
        .iter()
        .filter(|p| !is_teammate(state, active, p.id))
        .map(|p| effective_team_score(state, p.id))
        .max()
        .unwrap_or(i16::MIN);
    if effective_team_score(state, target_player_id) == best_opp {
        state.telemetry.leader_sabotage_uses += 1;
    } else {
        state.telemetry.non_leader_sabotage_uses += 1;
    }
}
