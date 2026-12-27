use lablife_rules::types::{GameState, PlayerId};

/// Checks exact equality of all public state + `actor`'s private hand between a cached
/// determinized MCTS node and the live `root_state` (~50ns, catches opponent goal swaps,
/// board rotations, sanctuary/ward flags, sudden death, overdrive reshuffles, and market state).
#[inline]
pub(crate) fn public_and_actor_state_eq(a: &GameState, b: &GameState, actor: PlayerId) -> bool {
    if a.phase != b.phase
        || a.turn != b.turn
        || a.active_player_index != b.active_player_index
        || a.sudden_death != b.sudden_death
        || a.turn_moved != b.turn_moved
        || a.turn_played_card != b.turn_played_card
        || a.turn_used_avatar != b.turn_used_avatar
        || a.pending_hand_trim != b.pending_hand_trim
        || a.bonus_move_steps != b.bonus_move_steps
        || a.draw_pile.len() != b.draw_pile.len()
        || a.discard_pile.len() != b.discard_pile.len()
        || a.telemetry.reshuffles != b.telemetry.reshuffles
        || a.telemetry.dead_ends != b.telemetry.dead_ends
        || a.telemetry.voids != b.telemetry.voids
        || a.players.len() != b.players.len()
        || a.crossroads_cards != b.crossroads_cards
        || a.market_cards != b.market_cards
        || a.market_blind_streak != b.market_blind_streak
        || a.pending_chapter_pivots != b.pending_chapter_pivots
        || a.is_twin_explorers != b.is_twin_explorers
        || a.turn_scored_coords != b.turn_scored_coords
        || a.final_round_triggered != b.final_round_triggered
        || a.side_hustle_followup != b.side_hustle_followup
        || a.paused_move != b.paused_move
        || a.deferred_greed_depth != b.deferred_greed_depth
        || a.board != b.board
    {
        return false;
    }
    for (pa, pb) in a.players.iter().zip(b.players.iter()) {
        if pa.id != pb.id
            || pa.score != pb.score
            || pa.goal_card_id != pb.goal_card_id
            || pa.explorer != pb.explorer
            || pa.avatar_ability != pb.avatar_ability
            || pa.avatar_charges != pb.avatar_charges
            || pa.ward_until_turn != pb.ward_until_turn
            || pa.sabotage_immune_until_turn != pb.sabotage_immune_until_turn
            || pa.perimeter_shield_coord != pb.perimeter_shield_coord
            || pa.perimeter_shield_until_turn != pb.perimeter_shield_until_turn
            || pa.perimeter_protects_inhabitants != pb.perimeter_protects_inhabitants
            || pa.chapters_completed != pb.chapters_completed
            || pa.hand.len() != pb.hand.len()
        {
            return false;
        }
        if pa.id == actor && pa.hand != pb.hand {
            return false;
        }
    }
    true
}
