use crate::config::CharmCommandTreatment;
use crate::types::{ArchetypeState, SoloState, SplitMix64};
use labyrinth_rules::types::{CardDef, CardId, Power};
use std::sync::Arc;

/// Draws the top card from `draw_pile`, updating `known_top_deck_count` and
/// `known_bottom_deck_count` cleanly.
pub fn draw_top(state: &mut SoloState) -> Option<CardId> {
    if state.draw_pile.is_empty() {
        return None;
    }
    let card = state.draw_pile.remove(0);
    if state.known_top_deck_count > 0 {
        state.known_top_deck_count -= 1;
    }
    if state.known_bottom_deck_count > state.draw_pile.len() {
        state.known_bottom_deck_count = state.draw_pile.len();
    }
    Some(card)
}

/// Returns a card to the bottom of `draw_pile` (used by `Draw2Keep3ReturnBottom`).
/// Marks it known at the bottom so ISMCTS doesn't randomly teleport it back to top.
pub fn push_bottom_known(state: &mut SoloState, card_id: CardId) {
    state.draw_pile.push(card_id);
    state.known_bottom_deck_count = (state.known_bottom_deck_count + 1).min(state.draw_pile.len());
    if state.known_top_deck_count + state.known_bottom_deck_count > state.draw_pile.len() {
        state.known_top_deck_count = state
            .draw_pile
            .len()
            .saturating_sub(state.known_bottom_deck_count);
    }
}

/// Marks the top `count` cards of `draw_pile` as observable, trimming `known_bottom_deck_count`
/// if top and bottom known slices overlap so `known_top + known_bottom <= draw_pile.len()`.
pub fn mark_top_known(state: &mut SoloState, count: usize) {
    let target = count.min(state.draw_pile.len());
    state.known_top_deck_count = state.known_top_deck_count.max(target);
    if state.known_top_deck_count + state.known_bottom_deck_count > state.draw_pile.len() {
        state.known_bottom_deck_count = state
            .draw_pile
            .len()
            .saturating_sub(state.known_top_deck_count);
    }
}

/// Splits all 1..=N card IDs into shuffled playable pool + publicly `stripped_reserve`
/// (29 `Charm`/`Command` cards when `StripDeck91` is active).
pub fn prepare_initial_pool(
    cards: &[CardDef],
    treatment: CharmCommandTreatment,
    rng: &mut SplitMix64,
) -> (Vec<CardId>, Arc<[CardId]>) {
    let mut playable = Vec::with_capacity(cards.len());
    let mut stripped = Vec::new();
    for c in cards {
        if treatment == CharmCommandTreatment::StripDeck91
            && (c.has_power(Power::Charm) || c.has_power(Power::Command))
        {
            stripped.push(c.id);
        } else {
            playable.push(c.id);
        }
    }
    rng.shuffle(&mut playable);
    (playable, Arc::from(stripped))
}

/// Honest information-set determinization for Single-Observer ISMCTS (fixes C3!).
/// Zero-heap-allocation stack scratch buffer (`[CardId; 128]`).
///
/// Pools ALL face-down unseen cards across:
/// - `draw_pile[known_top .. len - known_bottom]`
/// - `clock_pile`
/// - `unseen_reserve` (critical: prevents end-of-deck card-counting oracle leaks!)
/// - face-down `tribute_piles` (in Devil's Arithmetic)
///
/// Keeps all public/observable cards strictly fixed: `board` (incl. `under_stack`), `hand`,
/// `discard_pile`, `crossroads_cards`, `stripped_reserve`, goals/contracts, `haul`, `bank`,
/// `draw_pile[..known_top]`, and `draw_pile[len - known_bottom..]`.
pub fn determinize_hidden_cards(state: &mut SoloState, rng: &mut SplitMix64) {
    let len = state.draw_pile.len();
    let kt = state.known_top_deck_count.min(len);
    let kb = state.known_bottom_deck_count.min(len - kt);
    let mid_end = len - kb;

    let mid_len = mid_end - kt;
    let clock_len = state.clock_pile.len();
    let reserve_len = state.unseen_reserve.len();
    let mut trib_lens = [0usize; 3];

    let mut stack_buf = [0u16; 128];
    let mut total = 0usize;
    let push_slice = |buf: &mut [CardId; 128], total: &mut usize, src: &[CardId]| {
        let end = (*total + src.len()).min(buf.len());
        let take = end - *total;
        buf[*total..end].copy_from_slice(&src[..take]);
        *total = end;
    };
    push_slice(&mut stack_buf, &mut total, &state.draw_pile[kt..mid_end]);
    push_slice(&mut stack_buf, &mut total, &state.clock_pile);
    push_slice(&mut stack_buf, &mut total, &state.unseen_reserve);

    if let ArchetypeState::DevilsArithmetic(da) = &state.mode {
        for (i, pile) in da.tribute_piles.iter().enumerate() {
            trib_lens[i] = pile.len();
            push_slice(&mut stack_buf, &mut total, pile);
        }
    }

    let pool = &mut stack_buf[..total];
    rng.shuffle(pool);

    let mut cursor = 0usize;
    state.draw_pile[kt..mid_end].copy_from_slice(&pool[cursor..cursor + mid_len]);
    cursor += mid_len;
    state.clock_pile.copy_from_slice(&pool[cursor..cursor + clock_len]);
    cursor += clock_len;
    if reserve_len > 0 {
        state.unseen_reserve = Arc::from(&pool[cursor..cursor + reserve_len]);
        cursor += reserve_len;
    }

    if let ArchetypeState::DevilsArithmetic(da) = &mut state.mode {
        for (i, pile) in da.tribute_piles.iter_mut().enumerate() {
            let n = trib_lens[i];
            pile.copy_from_slice(&pool[cursor..cursor + n]);
            cursor += n;
        }
    }

    // Also randomize hidden RNG seed so future random tiebreaks/draws don't repeat identically.
    state.rng = SplitMix64::new(rng.next_u64());
}

/// Checks whether a card shares at least one power with another card.
#[inline]
pub fn shares_any_power(cards: &[CardDef], a: CardId, b: CardId) -> bool {
    let ma = cards[(a as usize) - 1].power_mask();
    let mb = cards[(b as usize) - 1].power_mask();
    (ma & mb) != 0
}
