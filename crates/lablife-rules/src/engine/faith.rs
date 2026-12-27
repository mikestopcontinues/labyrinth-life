use super::actions::{can_chain_into_power, power_is_live};
use super::active_goal_power_mask;
use crate::types::{FaithMode, GameState, PendingPowerContext, Power, PowerSourceKey};

/// Returns all legal live `(source_key, power, is_table_fallback)` choices for `Power::Faith`.
/// Shared across legal action generation, action execution, and neural encoder previews so
/// `Faith` liveness and `FaithMode::TableGoalFallback` can never drift apart.
pub fn legal_faith_choices(
    state: &GameState,
    pending: &PendingPowerContext,
) -> Vec<(PowerSourceKey, Power, bool)> {
    let a_idx = state.active_player_index as usize;
    let active = &state.players[a_idx];
    let mut out = Vec::new();
    let mut seen_mask = 0u16;

    if let Some(goal_id) = active.goal_card_id {
        let goal = state.card(goal_id);
        let src = PowerSourceKey::Faith(goal_id);
        let goal_mask = active_goal_power_mask(state, active);
        for p in goal.powers {
            if (goal_mask & p.bit()) == 0
                || (seen_mask & p.bit()) != 0
                || !can_chain_into_power(&state.ruleset, pending, src, p)
            {
                continue;
            }
            let mut child_sources = pending.chain_sources.clone();
            child_sources.push(src);
            let child = PendingPowerContext {
                power: p,
                source_key: src,
                chain_sources: child_sources,
                chain_powers_mask: pending.chain_powers_mask | p.bit(),
                greed_depth: pending.greed_depth,
            };
            if power_is_live(state, &child) {
                seen_mask |= p.bit();
                out.push((src, p, false));
            }
        }
    }

    if !out.is_empty() || state.ruleset.faith_mode != FaithMode::TableGoalFallback {
        return out;
    }

    // Fallback: own Goal yielded 0 live chain-legal powers -> scan other players' face-up Goals.
    for other in &state.players {
        if other.id == active.id {
            continue;
        }
        let Some(goal_id) = other.goal_card_id else {
            continue;
        };
        let goal = state.card(goal_id);
        let src = PowerSourceKey::Faith(goal_id);
        let goal_mask = active_goal_power_mask(state, other);
        for p in goal.powers {
            if (goal_mask & p.bit()) == 0
                || (seen_mask & p.bit()) != 0
                || !can_chain_into_power(&state.ruleset, pending, src, p)
            {
                continue;
            }
            let mut child_sources = pending.chain_sources.clone();
            child_sources.push(src);
            let child = PendingPowerContext {
                power: p,
                source_key: src,
                chain_sources: child_sources,
                chain_powers_mask: pending.chain_powers_mask | p.bit(),
                greed_depth: pending.greed_depth,
            };
            if power_is_live(state, &child) {
                seen_mask |= p.bit();
                out.push((src, p, true));
            }
        }
    }

    out
}
