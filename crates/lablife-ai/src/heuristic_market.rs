use lablife_core::next_rng;
use lablife_rules::engine::{active_goal_power_mask, is_teammate, shares_power_with_goal};
use lablife_rules::types::{CardId, GameAction, GameState, PlayerId};

pub(crate) fn pick_best_by_score<F>(
    actions: &[GameAction],
    mut scorer: F,
    rng_state: &mut u32,
    temperature: f32,
) -> GameAction
where
    F: FnMut(GameAction) -> f32,
{
    let mut best_score = f32::NEG_INFINITY;
    let mut best_actions: Vec<GameAction> = Vec::new();
    for &action in actions {
        let noise = if temperature > 0.0 {
            let (ns, r) = next_rng(*rng_state);
            *rng_state = ns;
            ((r as f32) - 0.5) * temperature
        } else {
            0.0
        };
        let score = scorer(action) + noise;
        if score > best_score + 1e-6 {
            best_score = score;
            best_actions.clear();
            best_actions.push(action);
        } else if (score - best_score).abs() <= 1e-6 {
            best_actions.push(action);
        }
    }
    let (ns, r) = next_rng(*rng_state);
    *rng_state = ns;
    let idx = ((r * best_actions.len() as f64).floor() as usize).min(best_actions.len() - 1);
    best_actions[idx]
}

/// Scores a `DraftMarketCard` choice for Heuristic AI (used as our upgraded calibration opponent
/// on Wave-B `OpenMarket`): rewards Goal match, power diversity, outer portals, and leader hate-draft.
pub(crate) fn score_draft_market_action(
    state: &GameState,
    actor_id: PlayerId,
    action: GameAction,
) -> f32 {
    let me = &state.players[actor_id as usize];
    if let GameAction::DraftMarketCard { card_id } = action {
        if let Some(cid) = card_id {
            score_market_card(state, actor_id, me.hand.as_slice(), cid)
        } else {
            1.65
        }
    } else {
        -10.0
    }
}

fn score_market_card(
    state: &GameState,
    actor_id: PlayerId,
    hand: &[CardId],
    cid: CardId,
) -> f32 {
    let me = &state.players[actor_id as usize];
    let card = state.card(cid);
    let mut score = 0.0f32;
    if shares_power_with_goal(state, me, cid) {
        score += 2.2;
    }
    let mut hand_mask = 0u16;
    for &hc in hand {
        hand_mask |= state.card(hc).power_mask();
    }
    let new_p = (card.power_mask() & !hand_mask).count_ones() as f32;
    score += new_p * 0.45;
    let exits = card.tiles.iter().filter(|t| t.has_outer_portal()).count() as f32;
    score += exits * 0.12;
    let cmask = card.power_mask();
    for p in &state.players {
        if !is_teammate(state, p.id, actor_id)
            && (active_goal_power_mask(state, p) & cmask) != 0
        {
            score += if p.score >= me.score { 0.45 } else { 0.15 };
        }
    }
    score
}
