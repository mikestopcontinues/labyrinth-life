mod action;
mod action_ext;
mod action_overlay;
mod action_overlay_scratch;
mod candidates;
mod state;
mod state_ext;
mod state_tail;
#[cfg(test)]
mod tests;

use crate::heuristic::{evaluate_move_outlook_and_runway_with_overlay2, opponent_threat_weight};
use action::encode_actions_with_ctx;
pub use candidates::get_candidate_actions;
use lablife_rules::engine::{
    active_goal_power_mask, get_acting_player_index, shares_power_with_goal,
};
use lablife_rules::graph::{BoardOverlay2, HexFootprint};
use lablife_rules::hex::{ALL_EDGES, neighbor_coord};
use lablife_rules::types::{
    CharmMode, CommandMode, DefenseSlot, GameAction, GamePhase, GameState, HexCoord, LuckMode,
    PhilosophyMode, PlayerId, Power, RulesetSpec, STEPS_PER_MOVE, StealthMode,
};
use state::encode_state_with_ctx;

pub const RULE_DIM: usize = 64;
pub const STATE_DIM: usize = 384;
pub const ACTION_DIM: usize = 128;
pub const MAX_CANDIDATE_ACTIONS: usize = 64;
pub const MAX_PLAYERS: usize = 6;

/// Declarative schema fingerprint for the 2P–6P `v13` `AlphaZero` encoder (`LLNN` / `LLRB`).
pub const MP_ENCODER_SCHEMA: lablife_nn::FeatureSchema = lablife_nn::FeatureSchema::new(
    13,
    &[
        lablife_nn::FeatureGroup {
            name: "rule_film",
            len: RULE_DIM,
        },
        lablife_nn::FeatureGroup {
            name: "state_body",
            len: STATE_DIM - RULE_DIM,
        },
        lablife_nn::FeatureGroup {
            name: "action_token",
            len: ACTION_DIM,
        },
    ],
);
/// Branded 64-bit schema fingerprint for the 2P–6P `v13` `AlphaZero` encoder (`LLNN` / `LLRB`).
pub const MP_ENCODER_HASH_ID: lablife_core::EncoderHash =
    lablife_core::EncoderHash::new(MP_ENCODER_SCHEMA.schema_hash());
pub const MP_ENCODER_HASH: u64 = MP_ENCODER_HASH_ID.as_u64();

#[inline]
#[must_use]
pub const fn is_power_sanctuary(p: Power, rs: &RulesetSpec) -> bool {
    matches!(
        (p, rs.defense),
        (Power::KnowHow, DefenseSlot::KnowHow { .. })
            | (Power::Luck, DefenseSlot::Luck { .. })
            | (Power::Philosophy, DefenseSlot::Philosophy { .. })
    )
}

#[inline]
#[must_use]
pub const fn is_effective_sabotage(p: Power, rs: &RulesetSpec) -> bool {
    !is_power_sanctuary(p, rs) && p.is_sabotage()
}

/// 12-dim semantic effect descriptor for any Labyrinth Life power, ruleset-aware for `v13`.
#[inline]
#[must_use]
pub const fn power_semantic_tags_for_ruleset(p: Power, rs: &RulesetSpec) -> [f32; 12] {
    // [moves_self, moves_opp, reorient_self, reorient_opp, mutates_board, removes_swaps,
    //  chains_power, extra_turn, cycles_cards, targets_opp, shortcut, is_sabotage]
    match p {
        Power::Deviance => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        Power::KnowHow => match rs.defense {
            DefenseSlot::KnowHow { .. } => {
                [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
            }
            DefenseSlot::None { .. }
            | DefenseSlot::Luck { .. }
            | DefenseSlot::Philosophy { .. } => {
                [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            }
        },
        Power::Command => match rs.command {
            CommandMode::Canon5 | CommandMode::Canon3 => {
                [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0]
            }
            CommandMode::Hijack3 => [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5],
        },
        Power::Charm => match rs.charm {
            CharmMode::FlipOnly => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0],
            CharmMode::PeekAndSwap => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 1.0, 0.0, 0.8],
            CharmMode::FlipAndPeek => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.3, 1.0, 0.0, 1.0],
        },
        Power::Philosophy => match rs.philosophy_mode() {
            None => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            Some(PhilosophyMode::DiscardBlindTop) => {
                [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.6, 0.0, 0.0, 0.0]
            }
            Some(PhilosophyMode::DiscardDraw2Pick1) => {
                [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 0.0, 0.0, 0.0]
            }
            Some(PhilosophyMode::DiscardDraw1Hand | PhilosophyMode::KeepGoalHand) => {
                [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]
            }
        },
        Power::Luck => match rs.luck_mode() {
            None => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            Some(LuckMode::Draw3Keep3 | LuckMode::Draw2Keep3 | LuckMode::ReplaceHand) => {
                [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]
            }
        },
        Power::Brawn | Power::Logic => [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        Power::Creativity => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0],
        Power::Wit | Power::Faith | Power::Lust => {
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        }
        Power::Greed => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        Power::Gusto => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        Power::Stealth => match rs.stealth {
            StealthMode::WhiteOnly
            | StealthMode::WhiteOrSameCard
            | StealthMode::SameCardOnly
            | StealthMode::LocalTeleport => {
                [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]
            }
        },
        Power::Curiosity => [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    }
}

#[inline]
pub(super) fn find_top_threats(
    state: &GameState,
    actor_id: PlayerId,
) -> (Option<PlayerId>, Option<PlayerId>) {
    let my_score = state.players[actor_id as usize].score;
    let mut best1: Option<(PlayerId, f32)> = None;
    let mut best2: Option<(PlayerId, f32)> = None;
    for p in &state.players {
        if p.id == actor_id {
            continue;
        }
        let w = opponent_threat_weight(state, p, my_score) + (p.score as f32) * 0.05;
        if best1.is_none_or(|(_, bw)| w > bw) {
            best2 = best1;
            best1 = Some((p.id, w));
        } else if best2.is_none_or(|(_, bw)| w > bw) {
            best2 = Some((p.id, w));
        }
    }
    (best1.map(|x| x.0), best2.map(|x| x.0))
}

#[inline]
pub(super) fn local_neighborhood_stats(
    state: &GameState,
    player_id: PlayerId,
    coord: HexCoord,
) -> (f32, f32, f32) {
    let player = &state.players[player_id as usize];
    let mut occ = 0.0f32;
    let mut matches = 0.0f32;
    for e in ALL_EDGES {
        let nc = neighbor_coord(coord, e);
        if let Some(placed) = state.board.get(&nc) {
            occ += 1.0;
            if shares_power_with_goal(state, player, placed.card_id) {
                matches += 1.0;
            }
        }
    }
    let on_match = state.board.get(&coord).map_or(0.0, |p| {
        if shares_power_with_goal(state, player, p.card_id) {
            1.0
        } else {
            0.0
        }
    });
    (occ / 6.0, matches / 6.0, on_match)
}

/// Shared precomputed per-state context (zero hidden-hand leakage: opponent hand cards are
/// consulted strictly when `p.card_known_by(pos, actor_id)` holds).
pub(super) struct EncodedContext {
    pub(super) actor_id: PlayerId,
    t1_opt: Option<PlayerId>,
    t2_opt: Option<PlayerId>,
    scores_before: [i16; MAX_PLAYERS],
    outlook_before: [f32; MAX_PLAYERS],
    runway_before: [f32; MAX_PLAYERS],
    matches_before_u32: [u32; MAX_PLAYERS],
    matches_before: [f32; MAX_PLAYERS],
    shielded_matches: [u32; MAX_PLAYERS],
    total_shielded_cards: u32,
    pub(super) footprints: [HexFootprint; MAX_PLAYERS],
    pub(super) opp_weights: [f32; MAX_PLAYERS],
    pub(super) inv_opp_w: f32,
    seen_counts: [u16; 16],
}

impl EncodedContext {
    fn compute(state: &GameState, record_footprints: bool) -> Self {
        let actor_id = get_acting_player_index(state).unwrap_or(state.active_player_index);
        let me = &state.players[actor_id as usize];
        let (t1_opt, t2_opt) = find_top_threats(state, actor_id);
        let steps = STEPS_PER_MOVE;

        let mut goal_masks = [0u16; MAX_PLAYERS];
        for p in &state.players {
            goal_masks[p.id as usize] = active_goal_power_mask(state, p);
        }
        let mut matches_before_u32 = [0u32; MAX_PLAYERS];
        let mut shielded_matches = [0u32; MAX_PLAYERS];
        let mut total_shielded_cards = 0u32;
        let mut seen_counts = [0u16; 16];
        for placed in state.board.values() {
            let c = state.card(placed.card_id);
            let cmask = c.power_mask();
            let card_shielded = lablife_rules::engine::is_card_id_shielded(state, placed.card_id);
            if card_shielded {
                total_shielded_cards += 1;
            }
            for p in &state.players {
                let i = p.id as usize;
                if (goal_masks[i] & cmask) != 0 {
                    matches_before_u32[i] += 1;
                    if card_shielded {
                        shielded_matches[i] += 1;
                    }
                }
            }
            seen_counts[c.powers[0].index()] += 1;
            seen_counts[c.powers[1].index()] += 1;
            for &u in placed.under_stack_slice() {
                let uc = state.card(u);
                seen_counts[uc.powers[0].index()] += 1;
                seen_counts[uc.powers[1].index()] += 1;
            }
        }
        for &cid in &state.discard_pile {
            let c = state.card(cid);
            seen_counts[c.powers[0].index()] += 1;
            seen_counts[c.powers[1].index()] += 1;
        }
        if let GamePhase::SelectSwappedGoal {
            player_id,
            ref candidates,
            ..
        } = state.phase
            && player_id == actor_id
        {
            for &cid in candidates {
                let c = state.card(cid);
                seen_counts[c.powers[0].index()] += 1;
                seen_counts[c.powers[1].index()] += 1;
            }
        }
        for p in &state.players {
            if let Some(gid) = p.goal_card_id {
                let g = state.card(gid);
                seen_counts[g.powers[0].index()] += 1;
                seen_counts[g.powers[1].index()] += 1;
            }
            // Count only opponent hand cards explicitly revealed to `actor_id` (own hand is encoded separately at state[304..320]).
            if p.id != actor_id {
                for (pos, &cid) in p.hand.iter().enumerate() {
                    if p.card_known_by(pos, actor_id) {
                        let c = state.card(cid);
                        seen_counts[c.powers[0].index()] += 1;
                        seen_counts[c.powers[1].index()] += 1;
                    }
                }
            }
        }

        let mut scores_before = [0i16; MAX_PLAYERS];
        let mut outlook_before = [0.0f32; MAX_PLAYERS];
        let mut runway_before = [0.0f32; MAX_PLAYERS];
        let mut matches_before = [0.0f32; MAX_PLAYERS];
        let mut footprints = [HexFootprint::new(); MAX_PLAYERS];
        let mut opp_weights = [0.0f32; MAX_PLAYERS];
        let mut opp_weight_sum = 0.0f32;

        for p in &state.players {
            let i = p.id as usize;
            scores_before[i] = p.score;
            let mb = matches_before_u32[i];
            matches_before[i] = mb as f32;
            if let Some(ex) = p.explorer {
                let fp_opt = if record_footprints {
                    Some(&mut footprints[i])
                } else {
                    None
                };
                let (out, rw) = evaluate_move_outlook_and_runway_with_overlay2(
                    state,
                    p.id,
                    ex,
                    steps,
                    true,
                    2,
                    BoardOverlay2::None,
                    Some(mb),
                    fp_opt,
                );
                outlook_before[i] = out;
                runway_before[i] = rw as f32;
            }
            if p.id != actor_id {
                let w = opponent_threat_weight(state, p, me.score);
                opp_weights[i] = w;
                opp_weight_sum += w;
            }
        }
        let inv_opp_w = if opp_weight_sum > 1e-6 {
            1.0 / opp_weight_sum
        } else {
            0.0
        };

        Self {
            actor_id,
            t1_opt,
            t2_opt,
            scores_before,
            outlook_before,
            runway_before,
            matches_before_u32,
            matches_before,
            shielded_matches,
            total_shielded_cards,
            footprints,
            opp_weights,
            inv_opp_w,
            seen_counts,
        }
    }
}

pub fn encode_state_and_actions(
    state: &GameState,
    actions: &[GameAction],
) -> ([f32; STATE_DIM], Vec<[f32; ACTION_DIM]>) {
    let ctx = EncodedContext::compute(state, true);
    let sf = encode_state_with_ctx(state, &ctx);
    let af = encode_actions_with_ctx(state, actions, &ctx, false);
    (sf, af)
}

pub fn encode_state_and_actions_legal(
    state: &GameState,
    legal_actions: &[GameAction],
) -> ([f32; STATE_DIM], Vec<[f32; ACTION_DIM]>) {
    let ctx = EncodedContext::compute(state, true);
    let sf = encode_state_with_ctx(state, &ctx);
    let af = encode_actions_with_ctx(state, legal_actions, &ctx, true);
    (sf, af)
}

pub fn encode_actions_legal(
    state: &GameState,
    legal_actions: &[GameAction],
) -> Vec<[f32; ACTION_DIM]> {
    let ctx = EncodedContext::compute(state, true);
    encode_actions_with_ctx(state, legal_actions, &ctx, true)
}

pub fn encode_state(state: &GameState) -> [f32; STATE_DIM] {
    let ctx = EncodedContext::compute(state, false);
    encode_state_with_ctx(state, &ctx)
}

pub fn encode_actions(state: &GameState, actions: &[GameAction]) -> Vec<[f32; ACTION_DIM]> {
    let ctx = EncodedContext::compute(state, true);
    encode_actions_with_ctx(state, actions, &ctx, false)
}
