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
    active_goal_power_mask, get_acting_player_index, is_teammate, shares_power_with_goal,
};
use lablife_rules::graph::{BoardOverlay2, HexFootprint};
use lablife_rules::hex::{ALL_EDGES, neighbor_coord};
use lablife_rules::types::{
    CommandMode, DevianceMode, GameAction, GamePhase, GameState, GoalSwapSource, HexCoord,
    KnowHowMode, LuckMode, PlayerId, Power, RulesetConfig,
};
use state::encode_state_with_ctx;

pub const RULE_DIM: usize = 64;
pub const STATE_DIM: usize = 384;
pub const ACTION_DIM: usize = 128;
pub const V11_ACTION_DIM: usize = 112;
pub const V6_ACTION_DIM: usize = 96;
pub const MAX_CANDIDATE_ACTIONS: usize = 64;
pub const MAX_PLAYERS: usize = 6;

/// Declarative schema fingerprint for the 2P–6P `AlphaZero` encoder (`LLNN` / `LLRB`).
pub const MP_ENCODER_SCHEMA: lablife_nn::FeatureSchema = lablife_nn::FeatureSchema::new(
    12,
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
/// Branded 64-bit schema fingerprint for the 2P–6P `AlphaZero` encoder (`LLNN` / `LLRB`).
pub const MP_ENCODER_HASH_ID: lablife_core::EncoderHash =
    lablife_core::EncoderHash::new(MP_ENCODER_SCHEMA.schema_hash());
pub const MP_ENCODER_HASH: u64 = MP_ENCODER_HASH_ID.as_u64();

#[inline]
pub fn is_power_sanctuary(p: Power, rs: &RulesetConfig) -> bool {
    (p == Power::Deviance && rs.deviance_mode == DevianceMode::Sanctuary)
        || (p == Power::KnowHow && rs.know_how_mode == KnowHowMode::Sanctuary)
        || (p == Power::Luck && rs.luck_mode == LuckMode::Sanctuary)
}

#[inline]
pub fn is_effective_sabotage(p: Power, rs: &RulesetConfig) -> bool {
    !is_power_sanctuary(p, rs) && p.is_sabotage()
}

/// 12-dim semantic effect descriptor for any Labyrinth Life power, ruleset-aware so Sanctuary,
/// Luck Keep-3, Know-How Remove+Draw, and Command Positional-Only expose their true mechanics.
#[inline]
pub fn power_semantic_tags_for_ruleset(p: Power, rs: &RulesetConfig) -> [f32; 12] {
    // [moves_self, moves_opp, reorient_self, reorient_opp, mutates_board, removes_swaps,
    //  chains_power, extra_turn, cycles_cards, targets_opp, shortcut, is_sabotage]
    match p {
        Power::Deviance => match rs.deviance_mode {
            DevianceMode::Sanctuary => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            DevianceMode::SwapCards => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        },
        Power::KnowHow => match rs.know_how_mode {
            KnowHowMode::Sanctuary => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            KnowHowMode::RemoveAndDraw => {
                [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.7, 0.0, 0.0, 0.8]
            }
            KnowHowMode::RemoveOnly => [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        },
        Power::Command => match rs.command_mode {
            CommandMode::PositionalOnly => {
                [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5]
            }
            CommandMode::Canonical => [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0],
            CommandMode::HijackScore => {
                [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5]
            }
        },
        Power::Charm => [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0],
        Power::Philosophy => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        Power::Luck => match rs.luck_mode {
            LuckMode::Sanctuary => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            LuckMode::TopDeckPower => [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.5, 0.0, 0.0, 0.0],
            LuckMode::DiscardAndDraw | LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => {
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
        Power::Stealth => [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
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
        if is_teammate(state, p.id, actor_id) {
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

/// Shared precomputed per-state context so `encode_state_and_actions` computes board goal-match
/// counts, seen power histograms, threat weights, and fused `(outlook, runway, footprint)` ONCE
/// per leaf instead of scanning the board 14 times and running 24 separate depth-7 walks.
pub(super) struct EncodedContext {
    pub(super) actor_id: PlayerId,
    t1_opt: Option<PlayerId>,
    t2_opt: Option<PlayerId>,
    scores_before: [i16; MAX_PLAYERS],
    outlook_before: [f32; MAX_PLAYERS],
    runway_before: [f32; MAX_PLAYERS],
    matches_before_u32: [u32; MAX_PLAYERS],
    matches_before: [f32; MAX_PLAYERS],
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
        let steps = lablife_rules::types::STEPS_PER_MOVE;

        // Precompute active goal power masks once, then compute BOTH per-player board goal matches
        // AND seen card power histograms in ONE single board scan!
        let mut goal_masks = [0u16; MAX_PLAYERS];
        for p in &state.players {
            goal_masks[p.id as usize] = active_goal_power_mask(state, p);
        }
        let mut matches_before_u32 = [0u32; MAX_PLAYERS];
        let mut seen_counts = [0u16; 16];
        for placed in state.board.values() {
            let c = state.card(placed.card_id);
            let cmask = c.power_mask();
            for p in &state.players {
                let i = p.id as usize;
                if (goal_masks[i] & cmask) != 0 {
                    matches_before_u32[i] += 1;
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
        for &cid in &state.crossroads_cards {
            let c = state.card(cid);
            seen_counts[c.powers[0].index()] += 1;
            seen_counts[c.powers[1].index()] += 1;
        }
        for &cid in &state.market_cards {
            let c = state.card(cid);
            seen_counts[c.powers[0].index()] += 1;
            seen_counts[c.powers[1].index()] += 1;
        }
        if let GamePhase::SelectSwappedGoal {
            player_id,
            source: GoalSwapSource::Drawn(ref cands),
            ..
        } = state.phase
            && player_id == actor_id
        {
            for &cid in cands {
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
            if !is_teammate(state, p.id, actor_id) {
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
            footprints,
            opp_weights,
            inv_opp_w,
            seen_counts,
        }
    }
}

/// Fused state + action encoder sharing a single `EncodedContext` (bit-for-bit identical to
/// `(encode_state(state), encode_actions(state, actions))` at ~3x lower CPU cost).
pub fn encode_state_and_actions(
    state: &GameState,
    actions: &[GameAction],
) -> ([f32; STATE_DIM], Vec<[f32; ACTION_DIM]>) {
    let ctx = EncodedContext::compute(state, true);
    let sf = encode_state_with_ctx(state, &ctx);
    let af = encode_actions_with_ctx(state, actions, &ctx, false);
    (sf, af)
}

/// Fused state + action encoder for callers that ALREADY obtained `legal_actions` from
/// `get_candidate_actions(state)` / `get_legal_actions(state)`: unlocks zero-clone board-power
/// overlay fast paths without re-running connectivity BFSs.
pub fn encode_state_and_actions_legal(
    state: &GameState,
    legal_actions: &[GameAction],
) -> ([f32; STATE_DIM], Vec<[f32; ACTION_DIM]>) {
    let ctx = EncodedContext::compute(state, true);
    let sf = encode_state_with_ctx(state, &ctx);
    let af = encode_actions_with_ctx(state, legal_actions, &ctx, true);
    (sf, af)
}

/// Action encoder for callers whose `legal_actions` came from `get_candidate_actions(state)`.
pub fn encode_actions_legal(
    state: &GameState,
    legal_actions: &[GameAction],
) -> Vec<[f32; ACTION_DIM]> {
    let ctx = EncodedContext::compute(state, true);
    encode_actions_with_ctx(state, legal_actions, &ctx, true)
}

/// Extracts a 384-dim generalist v5 state vector whose leading `RULE_DIM = 64` dims form the
/// dedicated `FiLM` rule-conditioning input for every residual block.
/// Uses ONLY public information + actor's own hand.
pub fn encode_state(state: &GameState) -> [f32; STATE_DIM] {
    let ctx = EncodedContext::compute(state, false);
    encode_state_with_ctx(state, &ctx)
}

/// Extracts a 112-dim v7/v8/v9 feature vector for every candidate action, including multi-opponent
/// 1-step tactical deltas, `PlayCard` best-power preview, ruleset-aware semantic power tags,
/// and dedicated Sanctuary / Luck-Keep / `ChooseVoidGoal` quality signals.
pub fn encode_actions(state: &GameState, actions: &[GameAction]) -> Vec<[f32; ACTION_DIM]> {
    let ctx = EncodedContext::compute(state, true);
    encode_actions_with_ctx(state, actions, &ctx, false)
}
