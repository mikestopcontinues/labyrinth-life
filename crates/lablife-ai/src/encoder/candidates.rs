use super::MAX_CANDIDATE_ACTIONS;
use crate::heuristic::prune_candidate_indices;
use lablife_rules::engine::{get_acting_player_index, get_legal_actions};
use lablife_rules::types::{ConnectivityMode, GameAction, GamePhase, GameState};

/// Deterministic, stratified high-recall candidate action selector (up to `MAX_CANDIDATE_ACTIONS = 64`).
pub fn get_candidate_actions(state: &GameState, _rng_state: &mut u32) -> Vec<GameAction> {
    let raw_limit = if state.ruleset.connectivity_mode == ConnectivityMode::TouchedOnly {
        360
    } else {
        120
    };
    let raw = get_legal_actions(state, raw_limit);
    if raw.len() <= MAX_CANDIDATE_ACTIONS {
        return raw;
    }
    debug_assert!(raw.len() <= 384, "raw_limit must fit in [u64; 6] bitmask");
    let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
    let mut det_rng = 0x9E37_79B9u32 ^ state.turn.wrapping_mul(0x85EB_CA6B);

    let mut selected = Vec::with_capacity(MAX_CANDIDATE_ACTIONS);
    // Stack bitmask over `raw` indices (6 * 64 = 384 >= raw_limit = 360) — zero heap allocation!
    let mut seen_idx = [0u64; 6];
    let mark_idx = |seen: &mut [u64; 6], idx: usize| -> bool {
        let word = idx >> 6;
        let bit = 1u64 << (idx & 63);
        if (seen[word] & bit) != 0 {
            false
        } else {
            seen[word] |= bit;
            true
        }
    };
    let is_seen =
        |seen: &[u64; 6], idx: usize| -> bool { (seen[idx >> 6] & (1u64 << (idx & 63))) != 0 };

    for (idx, &a) in raw.iter().enumerate() {
        if matches!(
            a,
            GameAction::UseAvatarAbility
                | GameAction::ChooseTurnOrder { .. }
                | GameAction::GreedReinventGoal { .. }
                | GameAction::PauseMoveToPlay
        ) && mark_idx(&mut seen_idx, idx)
        {
            selected.push(a);
        }
    }

    if matches!(
        state.phase,
        GamePhase::PlayCard { .. } | GamePhase::SetupPlace { .. }
    ) {
        // `get_legal_actions` emits all placements for each hand card contiguously.
        // Track contiguous ranges on the stack (up to 8 hand cards); fall back only if non-contiguous.
        let mut ranges = [(0u16, 0usize, 0usize); 8];
        let mut n_ranges = 0usize;
        let mut contiguous = true;
        for (idx, &a) in raw.iter().enumerate() {
            if let GameAction::PlayCard { card_id, .. } | GameAction::SetupPlace { card_id, .. } = a
            {
                if n_ranges > 0
                    && ranges[n_ranges - 1].0 == card_id
                    && ranges[n_ranges - 1].2 == idx
                {
                    ranges[n_ranges - 1].2 = idx + 1;
                } else if n_ranges < 8 && !ranges[..n_ranges].iter().any(|r| r.0 == card_id) {
                    ranges[n_ranges] = (card_id, idx, idx + 1);
                    n_ranges += 1;
                } else {
                    contiguous = false;
                    break;
                }
            }
        }

        if contiguous {
            let n_cards = n_ranges.max(1);
            let budget = MAX_CANDIDATE_ACTIONS.saturating_sub(selected.len());
            let per_card = (budget / n_cards).max(1);
            let mut extra_budget = budget.saturating_sub(per_card * n_cards);
            for &(_, start, end) in &ranges[..n_ranges] {
                let len = end - start;
                let take = per_card
                    + if extra_budget > 0 {
                        extra_budget -= 1;
                        1
                    } else {
                        0
                    };
                let near_take = ((take * 3) / 4).max(1).min(len);
                for (offset, &act) in raw[start..(start + near_take)].iter().enumerate() {
                    let idx = start + offset;
                    if selected.len() < MAX_CANDIDATE_ACTIONS && mark_idx(&mut seen_idx, idx) {
                        selected.push(act);
                    }
                }
                let rem_take = take.saturating_sub(near_take);
                if rem_take > 0 && len > near_take {
                    let tail_start = start + near_take;
                    let tail_len = len - near_take;
                    let step = (tail_len as f32) / (rem_take as f32);
                    for k in 0..rem_take.min(tail_len) {
                        let idx = tail_start + ((k as f32) * step).floor() as usize;
                        if selected.len() < MAX_CANDIDATE_ACTIONS && mark_idx(&mut seen_idx, idx) {
                            selected.push(raw[idx]);
                        }
                    }
                }
            }
        } else {
            let mut by_card: Vec<(lablife_core::CardId, Vec<usize>)> = Vec::with_capacity(6);
            for (idx, &a) in raw.iter().enumerate() {
                if let GameAction::PlayCard { card_id, .. }
                | GameAction::SetupPlace { card_id, .. } = a
                {
                    if let Some((_, list)) = by_card.iter_mut().find(|(cid, _)| *cid == card_id) {
                        list.push(idx);
                    } else {
                        by_card.push((card_id, vec![idx]));
                    }
                }
            }
            let n_cards = by_card.len().max(1);
            let budget = MAX_CANDIDATE_ACTIONS.saturating_sub(selected.len());
            let per_card = (budget / n_cards).max(1);
            let mut extra_budget = budget.saturating_sub(per_card * n_cards);
            for (_, list) in by_card {
                let take = per_card
                    + if extra_budget > 0 {
                        extra_budget -= 1;
                        1
                    } else {
                        0
                    };
                let near_take = ((take * 3) / 4).max(1).min(list.len());
                for &idx in &list[..near_take] {
                    if selected.len() < MAX_CANDIDATE_ACTIONS && mark_idx(&mut seen_idx, idx) {
                        selected.push(raw[idx]);
                    }
                }
                let rem_take = take.saturating_sub(near_take);
                if rem_take > 0 && list.len() > near_take {
                    let tail = &list[near_take..];
                    let step = (tail.len() as f32) / (rem_take as f32);
                    for k in 0..rem_take.min(tail.len()) {
                        let idx = tail[((k as f32) * step).floor() as usize];
                        if selected.len() < MAX_CANDIDATE_ACTIONS && mark_idx(&mut seen_idx, idx) {
                            selected.push(raw[idx]);
                        }
                    }
                }
            }
        }
    } else {
        let tactical_cap = 48usize.min(MAX_CANDIDATE_ACTIONS.saturating_sub(selected.len()));
        let tactical_indices =
            prune_candidate_indices(state, &raw, tactical_cap, &mut det_rng, actor_id);
        for idx in tactical_indices {
            if selected.len() >= MAX_CANDIDATE_ACTIONS {
                break;
            }
            if mark_idx(&mut seen_idx, idx) {
                selected.push(raw[idx]);
            }
        }
    }

    // Stack bitmask for CardId < 256 (standard deck is 1..=120)
    let mut seen_cards = [0u64; 4];
    let mut extra_seen_cards: Vec<lablife_core::CardId> = Vec::new();
    let mut mark_card = |cid: lablife_core::CardId| -> bool {
        let c = cid as usize;
        if c < 256 {
            let w = c >> 6;
            let b = 1u64 << (c & 63);
            if (seen_cards[w] & b) != 0 {
                false
            } else {
                seen_cards[w] |= b;
                true
            }
        } else if extra_seen_cards.contains(&cid) {
            false
        } else {
            extra_seen_cards.push(cid);
            true
        }
    };
    for &a in &selected {
        if let GameAction::PlayCard { card_id, .. }
        | GameAction::SetupPlace { card_id, .. }
        | GameAction::PowerCreativity {
            hand_card_id: card_id,
            ..
        }
        | GameAction::PowerCreativityMarket {
            hand_card_id: card_id,
            ..
        } = a
        {
            mark_card(card_id);
        }
    }
    for (idx, &a) in raw.iter().enumerate() {
        if selected.len() >= MAX_CANDIDATE_ACTIONS {
            break;
        }
        if let GameAction::PlayCard { card_id, .. }
        | GameAction::SetupPlace { card_id, .. }
        | GameAction::PowerCreativity {
            hand_card_id: card_id,
            ..
        }
        | GameAction::PowerCreativityMarket {
            hand_card_id: card_id,
            ..
        } = a
            && mark_card(card_id)
            && mark_idx(&mut seen_idx, idx)
        {
            selected.push(a);
        }
    }

    if selected.len() < MAX_CANDIDATE_ACTIONS {
        let mut rem_indices = [0u16; 384];
        let mut rem_len = 0usize;
        for idx in 0..raw.len() {
            if !is_seen(&seen_idx, idx) {
                rem_indices[rem_len] = idx as u16;
                rem_len += 1;
            }
        }
        let need = MAX_CANDIDATE_ACTIONS - selected.len();
        if rem_len > 0 {
            let step = (rem_len as f32) / (need as f32);
            for k in 0..need.min(rem_len) {
                let pick = ((k as f32) * step).floor() as usize;
                let idx = rem_indices[pick.min(rem_len - 1)] as usize;
                if mark_idx(&mut seen_idx, idx) {
                    selected.push(raw[idx]);
                }
            }
        }
    }

    selected
}
