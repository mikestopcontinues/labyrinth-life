use super::actions::get_legal_actions;
use crate::graph::is_valid_tile_pos;
use crate::types::{
    AvatarAbility, CardId, ExhaustionResume, GamePhase, GameState, GoalSwapSource,
};

pub fn validate_invariants(state: &GameState) -> Vec<String> {
    let mut violations = Vec::new();
    let total_cards = state.cards.len();
    let mut seen = vec![false; total_cards];
    let mut seen_count = 0usize;

    let mut mark = |id: CardId, zone: &str, violations: &mut Vec<String>| {
        if id == 0 || (id as usize) > total_cards {
            violations.push(format!("Invalid card id {id} in {zone}"));
            return;
        }
        let idx = (id - 1) as usize;
        if seen[idx] {
            violations.push(format!("Duplicate card {id} in {zone}"));
        } else {
            seen[idx] = true;
            seen_count += 1;
        }
    };

    for &id in &state.draw_pile {
        mark(id, "draw_pile", &mut violations);
    }
    for &id in &state.discard_pile {
        mark(id, "discard_pile", &mut violations);
    }
    for &id in &state.crossroads_cards {
        mark(id, "crossroads_cards", &mut violations);
    }
    for &id in &state.market_cards {
        mark(id, "market_cards", &mut violations);
    }
    if let GamePhase::SelectSwappedGoal {
        source: GoalSwapSource::Drawn(ref cands),
        ..
    } = state.phase
    {
        for &id in cands {
            mark(id, "drawn_goal_candidates", &mut violations);
        }
    }
    for placed in state.board.values() {
        mark(placed.card_id, "board", &mut violations);
        for &u in placed.under_stack_slice() {
            mark(u, "under_stack", &mut violations);
        }
    }
    let is_setup = matches!(
        state.phase,
        GamePhase::SetupGoal { .. }
            | GamePhase::SetupPlace { .. }
            | GamePhase::SetupExplorer { .. }
    );
    let base_max_hand = state.max_hand_size() as usize;
    let active_max_hand: usize = match state.phase {
        GamePhase::TrimHand { .. } | GamePhase::DrawExhausted { .. } => usize::MAX,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            ..
        }
        | GamePhase::DraftMarket {
            resume: ExhaustionResume::GreedBonus { .. },
        } => base_max_hand + 1,
        GamePhase::SetupGoal { .. }
        | GamePhase::SetupPlace { .. }
        | GamePhase::SetupExplorer { .. }
        | GamePhase::ChooseTurnOrder
        | GamePhase::Move(_)
        | GamePhase::ChooseVoidGoal { .. }
        | GamePhase::SelectSwappedGoal { .. }
        | GamePhase::PlayCard {
            is_greed_bonus: false,
            ..
        }
        | GamePhase::ChoosePower { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::DraftMarket { .. }
        | GamePhase::GameOver { .. } => base_max_hand,
    };
    if let GamePhase::ResolvePower { ref pending, .. } = state.phase
        && state.ruleset.is_power_disabled(pending.power)
    {
        violations.push(format!(
            "Disabled power {:?} entered ResolvePower",
            pending.power
        ));
    }
    for (coord, placed) in state.board.iter() {
        match state.board.get(coord) {
            Some(found) if found.card_id == placed.card_id => {}
            _ => violations.push(format!("BoardMap grid/entries mismatch at {coord:?}")),
        }
    }
    for p in &state.players {
        if let Some(gid) = p.goal_card_id {
            mark(gid, "goal", &mut violations);
        }
        for &cid in &p.hand {
            mark(cid, "hand", &mut violations);
        }
        let mut max_allowed = if p.id == state.active_player_index {
            active_max_hand
        } else {
            base_max_hand
        };
        if p.id == state.active_player_index
            && state.turn_used_avatar
            && p.avatar_ability == AvatarAbility::CycleHand
        {
            max_allowed = max_allowed.saturating_add(2);
        }
        if !is_setup && p.hand.len() > max_allowed {
            violations.push(format!(
                "Player {} exceeded {max_allowed}-card hand cap ({}) in phase {:?}",
                p.id,
                p.hand.len(),
                state.phase
            ));
        }
        if let Some(ex) = p.explorer
            && !is_valid_tile_pos(&state.board, &state.cards, ex.pos)
        {
            violations.push(format!("Player {} stands on invalid tile", p.id));
        }
        if !state.ruleset.allow_negative_scores && p.score < 0 {
            violations.push(format!("Player {} negative score {}", p.id, p.score));
        }
    }

    if seen_count != total_cards {
        violations.push(format!("Card conservation: saw {seen_count}/{total_cards}"));
    }
    if !matches!(state.phase, GamePhase::GameOver { .. }) && get_legal_actions(state, 1).is_empty()
    {
        violations.push(format!("Deadlock: 0 legal actions in {:?}", state.phase));
    }

    violations
}
