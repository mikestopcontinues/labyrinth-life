use crate::heuristic::{
    evaluate_state_after_resolution, evaluate_state_for_player, prune_candidate_actions,
    AiDifficulty,
};
use lablife_core::next_rng;
use lablife_rules::engine::{
    active_goal_power_mask, apply_action_mut, get_acting_player_index, get_legal_actions,
    is_teammate, shares_power_with_goal,
};
use lablife_rules::types::{CardId, GameAction, GamePhase, GameState, PlayerId};
use std::cmp::Ordering;
use std::collections::BTreeMap;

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
        if score.is_nan() {
            continue;
        }
        if score > best_score + 1e-6 {
            best_score = score;
            best_actions.clear();
            best_actions.push(action);
        } else if (score - best_score).abs() <= 1e-6
            || (score.is_infinite()
                && score.is_sign_positive()
                && best_score.is_infinite()
                && best_score.is_sign_positive())
        {
            best_actions.push(action);
        }
    }
    if best_actions.is_empty() {
        return actions[0];
    }
    let (ns, r) = next_rng(*rng_state);
    *rng_state = ns;
    let idx = ((r * best_actions.len() as f64).floor() as usize).min(best_actions.len() - 1);
    best_actions[idx]
}

struct PowerScratch {
    next: GameState,
    follow: GameState,
}

fn score_choose_power_action_with_scratch(
    state: &GameState,
    action: GameAction,
    actor_id: PlayerId,
    difficulty: AiDifficulty,
    follow_cap: usize,
    local_rng: &mut u32,
    scratch: &mut PowerScratch,
) -> f32 {
    scratch.next.copy_from(state);
    if apply_action_mut(&mut scratch.next, action).is_err() {
        return -1e9;
    }
    if matches!(scratch.next.phase, GamePhase::GameOver { .. })
        || get_acting_player_index(&scratch.next) != Some(actor_id)
    {
        return evaluate_state_after_resolution(&scratch.next, actor_id, difficulty);
    }
    let next_acts = prune_candidate_actions(
        &scratch.next,
        get_legal_actions(&scratch.next, 140),
        follow_cap,
        local_rng,
        actor_id,
    );
    let mut best_follow = f32::NEG_INFINITY;
    for follow in next_acts {
        scratch.follow.copy_from(&scratch.next);
        if apply_action_mut(&mut scratch.follow, follow).is_ok() {
            let v = evaluate_state_after_resolution(&scratch.follow, actor_id, difficulty);
            if v > best_follow {
                best_follow = v;
            }
        }
    }
    if best_follow.is_finite() {
        best_follow
    } else {
        evaluate_state_after_resolution(&scratch.next, actor_id, difficulty)
    }
}

/// Evaluates a `ChoosePower` action (`ChoosePower` or `DeclinePower`): recurses into immediate
/// follow-up actions ONLY when `actor_id` remains the acting player in a non-terminal state.
pub(crate) fn score_choose_power_action(
    state: &GameState,
    action: GameAction,
    actor_id: PlayerId,
    difficulty: AiDifficulty,
    follow_cap: usize,
    local_rng: &mut u32,
) -> f32 {
    let mut next_scratch = state.clone();
    if apply_action_mut(&mut next_scratch, action).is_err() {
        return -1e9;
    }
    if matches!(next_scratch.phase, GamePhase::GameOver { .. })
        || get_acting_player_index(&next_scratch) != Some(actor_id)
    {
        return evaluate_state_after_resolution(&next_scratch, actor_id, difficulty);
    }
    let next_acts = prune_candidate_actions(
        &next_scratch,
        get_legal_actions(&next_scratch, 140),
        follow_cap,
        local_rng,
        actor_id,
    );
    let mut best_follow = f32::NEG_INFINITY;
    let mut follow_scratch: Option<GameState> = None;
    for follow in next_acts {
        let r2 = match follow_scratch.as_mut() {
            Some(sc) => {
                sc.copy_from(&next_scratch);
                sc
            }
            None => follow_scratch.insert(next_scratch.clone()),
        };
        if apply_action_mut(r2, follow).is_ok() {
            let v = evaluate_state_after_resolution(r2, actor_id, difficulty);
            if v > best_follow {
                best_follow = v;
            }
        }
    }
    if best_follow.is_finite() {
        best_follow
    } else {
        evaluate_state_after_resolution(&next_scratch, actor_id, difficulty)
    }
}

/// Inserts `(action, pre)` into a descending `total_cmp`-sorted bounded top-`cap` buffer,
/// preserving exact arrival order on equal scores (bit-exact with stable `sort_by` + `truncate`).
#[inline]
fn insert_top_k_play_card(
    list: &mut Vec<(GameAction, f32)>,
    action: GameAction,
    pre: f32,
    cap: usize,
) {
    let pos = list
        .iter()
        .position(|&(_, existing)| pre.total_cmp(&existing) == Ordering::Greater)
        .unwrap_or(list.len());
    if pos < cap {
        if list.len() == cap {
            list.pop();
        }
        list.insert(pos, (action, pre));
    }
}

/// Deterministic `BTreeMap`-backed beam search for `AiDifficulty::Hard` during `GamePhase::PlayCard`.
pub(crate) fn choose_hard_play_card_beam(
    state: &GameState,
    candidates: &[GameAction],
    actor_id: PlayerId,
    rng_state: &mut u32,
) -> Option<GameAction> {
    const PER_CARD_BEAM_CAP: usize = 5;

    let mut scratch: Option<GameState> = None;
    let mut by_card: BTreeMap<CardId, Vec<(GameAction, f32)>> = BTreeMap::new();
    let mut beam: Vec<GameAction> = Vec::new();

    for &action in candidates {
        if let GameAction::PlayCard { card_id, .. } = action {
            let next = match scratch.as_mut() {
                Some(sc) => {
                    sc.copy_from(state);
                    sc
                }
                None => scratch.insert(state.clone()),
            };
            if apply_action_mut(next, action).is_ok() {
                let pre = evaluate_state_for_player(next, actor_id, AiDifficulty::Hard);
                let list = by_card
                    .entry(card_id)
                    .or_insert_with(|| Vec::with_capacity(PER_CARD_BEAM_CAP));
                insert_top_k_play_card(list, action, pre, PER_CARD_BEAM_CAP);
            }
        } else if let GameAction::GreedReinventGoal { .. } = action {
            let next = match scratch.as_mut() {
                Some(sc) => {
                    sc.copy_from(state);
                    sc
                }
                None => scratch.insert(state.clone()),
            };
            if apply_action_mut(next, action).is_ok() {
                beam.push(action);
            }
        }
    }

    for list in by_card.values() {
        for &(action, _) in list {
            beam.push(action);
        }
    }
    if beam.is_empty() {
        return None;
    }

    let first_fallback = beam[0];
    let mut best_score = f32::NEG_INFINITY;
    let mut best_actions: Vec<GameAction> = Vec::new();
    let mut next_state = scratch.unwrap_or_else(|| state.clone());
    let mut power_scratch: Option<PowerScratch> = None;

    for action in beam {
        next_state.copy_from(state);
        if apply_action_mut(&mut next_state, action).is_err() {
            continue;
        }
        let mut score = evaluate_state_after_resolution(&next_state, actor_id, AiDifficulty::Hard);
        if matches!(next_state.phase, GamePhase::ChoosePower { .. }) {
            let power_choices = get_legal_actions(&next_state, 4);
            let mut best_pv = f32::NEG_INFINITY;
            let p_sc = power_scratch.get_or_insert_with(|| PowerScratch {
                next: next_state.clone(),
                follow: next_state.clone(),
            });
            for pc in power_choices {
                let pv = score_choose_power_action_with_scratch(
                    &next_state,
                    pc,
                    actor_id,
                    AiDifficulty::Hard,
                    10,
                    rng_state,
                    p_sc,
                );
                if pv > best_pv {
                    best_pv = pv;
                }
            }
            if best_pv.is_finite() {
                score = best_pv;
            }
        }

        if score.is_nan() {
            continue;
        }
        if score > best_score + 1e-6 {
            best_score = score;
            best_actions.clear();
            best_actions.push(action);
        } else if (score - best_score).abs() <= 1e-6 {
            best_actions.push(action);
        }
    }

    if best_actions.is_empty() {
        return Some(first_fallback);
    }
    let (ns, r) = next_rng(*rng_state);
    *rng_state = ns;
    let idx = ((r * best_actions.len() as f64).floor() as usize).min(best_actions.len() - 1);
    Some(best_actions[idx])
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

#[cfg(test)]
mod tests {
    use super::*;
    use lablife_rules::types::HexCoord;

    #[test]
    fn pick_best_by_score_falls_back_to_first_action_on_all_neg_inf_or_nan() {
        let actions = [GameAction::DeclinePower, GameAction::PowerFizzle];
        let mut rng = 42u32;
        assert_eq!(
            pick_best_by_score(&actions, |_| f32::NEG_INFINITY, &mut rng, 0.0),
            GameAction::DeclinePower
        );
        assert_eq!(
            pick_best_by_score(&actions, |_| f32::NAN, &mut rng, 0.5),
            GameAction::DeclinePower
        );
    }

    #[test]
    fn insert_top_k_play_card_matches_stable_total_cmp_sort_and_truncate() {
        let scores = [1.0f32, 2.0, -0.0, 0.0, 2.0, f32::NAN, 1.0, 3.5, 2.0, 1.0];
        let mut ref_vec: Vec<(GameAction, f32)> = scores
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                (
                    GameAction::PlayCard {
                        card_id: 1,
                        coord: HexCoord::new(i as i16, 0),
                        rotation: 0,
                    },
                    s,
                )
            })
            .collect();
        let mut bounded: Vec<(GameAction, f32)> = Vec::with_capacity(5);
        for &(a, s) in &ref_vec {
            insert_top_k_play_card(&mut bounded, a, s, 5);
        }
        ref_vec.sort_by(|a, b| b.1.total_cmp(&a.1));
        ref_vec.truncate(5);
        assert_eq!(bounded.len(), ref_vec.len());
        for ((ba, bs), (ra, rs)) in bounded.iter().zip(ref_vec.iter()) {
            assert_eq!(ba, ra);
            assert_eq!(bs.to_bits(), rs.to_bits());
        }
    }
}
