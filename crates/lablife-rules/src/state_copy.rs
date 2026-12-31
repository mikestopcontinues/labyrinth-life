use crate::types::{GameState, PlayerState};
use std::sync::Arc;

impl PlayerState {
    /// Copies all fields from `source` while reusing `self.hand` and `self.hand_known_by` allocations.
    #[inline]
    pub fn copy_from(&mut self, source: &Self) {
        let Self {
            id,
            score,
            goal_card_id,
            hand,
            hand_known_by,
            explorer,
            last_score_change_turn,
            sabotage_immune_until_turn,
            perimeter_shield_coord,
            perimeter_shield_until_turn,
            shielded_card_id,
            card_shield_until_turn,
            chapters_completed,
        } = source;
        self.id = *id;
        self.score = *score;
        self.goal_card_id = *goal_card_id;
        self.hand.clone_from(hand);
        self.hand_known_by.clone_from(hand_known_by);
        self.explorer = *explorer;
        self.last_score_change_turn = *last_score_change_turn;
        self.sabotage_immune_until_turn = *sabotage_immune_until_turn;
        self.perimeter_shield_coord = *perimeter_shield_coord;
        self.perimeter_shield_until_turn = *perimeter_shield_until_turn;
        self.shielded_card_id = *shielded_card_id;
        self.card_shield_until_turn = *card_shield_until_turn;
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
            turn_moved,
            turn_played_card,
            pending_hand_trim,
            bonus_move_steps,
            turn_start_score,
            turn_raw_score_delta,
            turn_scored_positive,
            move_start_had_safe_path,
            move_start_had_safe_neg_path,
            turn_scored_coords,
            pending_chapter_pivots,
            side_hustle_followup,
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
        self.turn_moved = *turn_moved;
        self.turn_played_card = *turn_played_card;
        self.pending_hand_trim = *pending_hand_trim;
        self.bonus_move_steps = *bonus_move_steps;
        self.turn_start_score = *turn_start_score;
        self.turn_raw_score_delta = *turn_raw_score_delta;
        self.turn_scored_positive = *turn_scored_positive;
        self.move_start_had_safe_path = *move_start_had_safe_path;
        self.move_start_had_safe_neg_path = *move_start_had_safe_neg_path;
        self.turn_scored_coords.clone_from(turn_scored_coords);
        self.pending_chapter_pivots = *pending_chapter_pivots;
        self.side_hustle_followup = *side_hustle_followup;
        self.phase.clone_from(phase);
        self.telemetry = *telemetry;
    }
}
