use crate::types::{GameState, PlayerState};
use std::sync::Arc;

impl PlayerState {
    /// Copies all fields from `source` while reusing `self.hand`'s heap allocation.
    #[inline]
    pub fn copy_from(&mut self, source: &Self) {
        let Self {
            id,
            score,
            goal_card_id,
            hand,
            explorer,
            last_score_change_turn,
            avatar_ability,
            avatar_charges,
            ward_until_turn,
            sabotage_immune_until_turn,
            perimeter_shield_coord,
            perimeter_shield_until_turn,
            perimeter_protects_inhabitants,
            chapters_completed,
        } = source;
        self.id = *id;
        self.score = *score;
        self.goal_card_id = *goal_card_id;
        self.hand.clone_from(hand);
        self.explorer = *explorer;
        self.last_score_change_turn = *last_score_change_turn;
        self.avatar_ability = *avatar_ability;
        self.avatar_charges = *avatar_charges;
        self.ward_until_turn = *ward_until_turn;
        self.sabotage_immune_until_turn = *sabotage_immune_until_turn;
        self.perimeter_shield_coord = *perimeter_shield_coord;
        self.perimeter_shield_until_turn = *perimeter_shield_until_turn;
        self.perimeter_protects_inhabitants = *perimeter_protects_inhabitants;
        self.chapters_completed = *chapters_completed;
    }
}

impl GameState {
    /// Copies all fields from `source` while reusing existing `Vec` capacities across
    /// `draw_pile`, `discard_pile`, `board`, `players`, `hand`s, and scratch lists.
    pub fn copy_from(&mut self, source: &Self) {
        let Self {
            rng_state,
            ruleset,
            target_points,
            cards,
            deck_power_counts,
            draw_pile,
            discard_pile,
            board,
            players,
            active_player_index,
            turn,
            sudden_death,
            turn_moved,
            turn_played_card,
            turn_used_avatar,
            pending_hand_trim,
            bonus_move_steps,
            turn_start_score,
            turn_raw_score_delta,
            turn_scored_positive,
            move_start_had_safe_path,
            move_start_had_safe_neg_path,
            turn_scored_coords,
            crossroads_cards,
            market_cards,
            market_blind_streak,
            pending_chapter_pivots,
            is_twin_explorers,
            final_round_triggered,
            side_hustle_followup,
            paused_move,
            deferred_greed_depth,
            phase,
            telemetry,
        } = source;

        self.rng_state = *rng_state;
        if !Arc::ptr_eq(&self.ruleset, ruleset) {
            self.ruleset = Arc::clone(ruleset);
        }
        self.target_points = *target_points;
        if !Arc::ptr_eq(&self.cards, cards) {
            self.cards = Arc::clone(cards);
        }
        self.deck_power_counts = *deck_power_counts;
        self.draw_pile.clone_from(draw_pile);
        self.discard_pile.clone_from(discard_pile);
        self.board.copy_from(board);
        if self.players.len() == players.len() {
            for (dst, src) in self.players.iter_mut().zip(players.iter()) {
                dst.copy_from(src);
            }
        } else {
            self.players.clone_from(players);
        }
        self.active_player_index = *active_player_index;
        self.turn = *turn;
        self.sudden_death = *sudden_death;
        self.turn_moved = *turn_moved;
        self.turn_played_card = *turn_played_card;
        self.turn_used_avatar = *turn_used_avatar;
        self.pending_hand_trim = *pending_hand_trim;
        self.bonus_move_steps = *bonus_move_steps;
        self.turn_start_score = *turn_start_score;
        self.turn_raw_score_delta = *turn_raw_score_delta;
        self.turn_scored_positive = *turn_scored_positive;
        self.move_start_had_safe_path = *move_start_had_safe_path;
        self.move_start_had_safe_neg_path = *move_start_had_safe_neg_path;
        self.turn_scored_coords.clone_from(turn_scored_coords);
        self.crossroads_cards.clone_from(crossroads_cards);
        self.market_cards.clone_from(market_cards);
        self.market_blind_streak = *market_blind_streak;
        self.pending_chapter_pivots = *pending_chapter_pivots;
        self.is_twin_explorers = *is_twin_explorers;
        self.final_round_triggered = *final_round_triggered;
        self.side_hustle_followup = *side_hustle_followup;
        self.paused_move = *paused_move;
        self.deferred_greed_depth = *deferred_greed_depth;
        self.phase.clone_from(phase);
        self.telemetry = *telemetry;
    }
}
