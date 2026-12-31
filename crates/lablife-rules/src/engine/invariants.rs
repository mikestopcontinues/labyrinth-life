use super::actions::get_legal_actions;
use crate::graph::is_valid_tile_pos;
use crate::types::{CardId, GamePhase, GameState};

#[must_use]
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
    if let GamePhase::SelectSwappedGoal { ref candidates, .. } = state.phase {
        for &id in candidates {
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
        GamePhase::TrimHand { .. } => usize::MAX,
        GamePhase::PlayCard {
            is_greed_bonus: true,
            ..
        }
        | GamePhase::PickGoalFromHand { .. } => base_max_hand + 1,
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
        | GamePhase::CharmSwap { .. }
        | GamePhase::GameOver { .. } => base_max_hand,
    };

    for (coord, placed) in state.board.iter() {
        match state.board.get(coord) {
            Some(found) if found.card_id == placed.card_id => {}
            _ => violations.push(format!("BoardMap grid/entries mismatch at {coord:?}")),
        }
    }

    for p in &state.players {
        if p.hand.len() != p.hand_known_by.len() {
            violations.push(format!(
                "Player {} hand/hand_known_by length mismatch ({} != {})",
                p.id,
                p.hand.len(),
                p.hand_known_by.len()
            ));
        }
        if let Some(gid) = p.goal_card_id {
            mark(gid, "goal", &mut violations);
        }
        for &cid in &p.hand {
            mark(cid, "hand", &mut violations);
        }
        let max_allowed = match state.phase {
            GamePhase::PickGoalFromHand { player_id, .. } if p.id == player_id => base_max_hand + 1,
            GamePhase::SetupGoal { .. }
            | GamePhase::SetupPlace { .. }
            | GamePhase::SetupExplorer { .. }
            | GamePhase::ChooseTurnOrder
            | GamePhase::Move(_)
            | GamePhase::ChooseVoidGoal { .. }
            | GamePhase::SelectSwappedGoal { .. }
            | GamePhase::PickGoalFromHand { .. }
            | GamePhase::PlayCard { .. }
            | GamePhase::ChoosePower { .. }
            | GamePhase::ResolvePower { .. }
            | GamePhase::CharmSwap { .. }
            | GamePhase::TrimHand { .. }
            | GamePhase::GameOver { .. } => {
                if p.id == state.active_player_index {
                    active_max_hand
                } else {
                    base_max_hand
                }
            }
        };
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
        if p.score < 0 {
            violations.push(format!("Player {} negative score {}", p.id, p.score));
        }
        if p.card_shield_until_turn > state.turn {
            match p.shielded_card_id {
                Some(scid) if state.board.values().any(|pl| pl.card_id == scid) => {}
                other => violations.push(format!(
                    "Player {} has active card shield on non-board card {other:?}",
                    p.id
                )),
            }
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
