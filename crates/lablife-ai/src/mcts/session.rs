use crate::encoder::MAX_PLAYERS;
use lablife_core::{next_rng, shuffle_in_place};
use lablife_rules::engine::get_acting_player_index;
use lablife_rules::types::{GameAction, GamePhase, GameState, PlayerId};

pub(super) struct MctsNode {
    pub(super) state: GameState,
    pub(super) actor_id: Option<PlayerId>,
    pub(super) actions: Vec<GameAction>,
    pub(super) logits: Vec<f32>,
    pub(super) priors: Vec<f32>,
    pub(super) eval_ego_v: [f32; MAX_PLAYERS],
    pub(super) children: Vec<Option<usize>>,
    pub(super) visits: u32,
    pub(super) in_flight: u16,
    pub(super) auto_steps: u8,
    pub(super) noised_priors: bool,
    /// Cumulative backed-up win probability for each absolute seat `0..N-1`.
    pub(super) value_sum: [f32; MAX_PLAYERS],
    pub(super) expanded: bool,
    pub(super) terminal_values: Option<[f32; MAX_PLAYERS]>,
}

impl MctsNode {
    pub(super) fn new(state: GameState) -> Self {
        Self::new_with_auto_steps(state, 0)
    }

    pub(super) fn new_with_auto_steps(state: GameState, auto_steps: u8) -> Self {
        let terminal_values = terminal_outcome(&state);
        let actor_id = get_acting_player_index(&state);
        Self {
            state,
            actor_id,
            actions: Vec::new(),
            logits: Vec::new(),
            priors: Vec::new(),
            eval_ego_v: [0.0; MAX_PLAYERS],
            children: Vec::new(),
            visits: 0,
            in_flight: 0,
            auto_steps,
            noised_priors: false,
            value_sum: [0.0; MAX_PLAYERS],
            expanded: terminal_values.is_some(),
            terminal_values,
        }
    }
}

pub(super) struct CachedTree {
    pub(super) nodes: Vec<MctsNode>,
    pub(super) root_idx: usize,
    /// Number of forced 1-action steps that MCTS already fast-forwarded inside `nodes[root_idx]`
    /// via `advance_forced_child`. Kept parked across real forced 1-action steps until the live
    /// game catches up (`pending_auto_steps == 0`), where `public_and_actor_state_eq` verifies
    /// exact state identity before reusing the subtree.
    pub(super) pending_auto_steps: u8,
}

/// Optional within-turn tree cache enabling zero-waste subtree reuse across consecutive phases
/// of the same player's turn (`ChooseTurnOrder -> PlayCard -> ChoosePower -> ResolvePower`)
/// whenever no hidden cards have been drawn or revealed.
#[derive(Default)]
pub struct MctsSession {
    trees: Vec<CachedTree>,
    last_actor: Option<PlayerId>,
    last_turn: u32,
    last_draw_len: usize,
    last_discard_len: usize,
    last_goals: [Option<lablife_core::CardId>; MAX_PLAYERS],
}

/// Lightweight stack snapshot of pre-action metadata needed by `MctsSession::advance_after_action_meta`
/// (replaces full `GameState::clone()` on every real move in eval/self-play!).
#[derive(Debug, Clone, Copy)]
pub struct SessionPrevMeta {
    pub actor: Option<PlayerId>,
    pub turn: u32,
    pub draw_len: usize,
    pub discard_len: usize,
    pub goals: [Option<lablife_core::CardId>; MAX_PLAYERS],
}

#[inline]
pub(super) fn capture_all_goals(state: &GameState) -> [Option<lablife_core::CardId>; MAX_PLAYERS] {
    let mut goals = [None; MAX_PLAYERS];
    for p in &state.players {
        goals[p.id as usize] = p.goal_card_id;
    }
    goals
}

impl SessionPrevMeta {
    #[inline]
    pub fn capture(state: &GameState) -> Self {
        Self {
            actor: get_acting_player_index(state),
            turn: state.turn,
            draw_len: state.draw_pile.len(),
            discard_len: state.discard_pile.len(),
            goals: capture_all_goals(state),
        }
    }
}

impl MctsSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.trees.clear();
        self.last_actor = None;
    }

    /// Call right after `chosen_action` is applied to advance cached subtrees cleanly.
    pub fn advance_after_action(
        &mut self,
        prev_state: &GameState,
        chosen_action: GameAction,
        next_state: &GameState,
    ) {
        self.advance_after_action_meta(
            SessionPrevMeta::capture(prev_state),
            chosen_action,
            next_state,
        );
    }

    /// Zero-clone variant using a pre-captured `SessionPrevMeta`.
    pub fn advance_after_action_meta(
        &mut self,
        prev: SessionPrevMeta,
        chosen_action: GameAction,
        next_state: &GameState,
    ) {
        if self.trees.is_empty() {
            self.last_actor = None;
            return;
        }
        let next_actor = get_acting_player_index(next_state);
        if prev.actor != next_actor
            || prev.turn != next_state.turn
            || prev.draw_len != next_state.draw_pile.len()
            || prev.discard_len != next_state.discard_pile.len()
        {
            self.clear();
            return;
        }
        if let Some(pid) = next_actor {
            let next_goals = capture_all_goals(next_state);
            if prev.goals != next_goals {
                self.clear();
                return;
            }
            let mut next_trees = Vec::with_capacity(self.trees.len());
            for mut t in self.trees.drain(..) {
                if t.pending_auto_steps > 0 {
                    t.pending_auto_steps -= 1;
                    if t.pending_auto_steps > 0
                        || t.nodes[t.root_idx].state.phase == next_state.phase
                    {
                        next_trees.push(t);
                    }
                    continue;
                }
                let r = &t.nodes[t.root_idx];
                if let Some(slot) = r.actions.iter().position(|&a| a == chosen_action)
                    && let Some(child_idx) = r.children[slot]
                {
                    let child = &t.nodes[child_idx];
                    if child.auto_steps == 0 {
                        if child.state.phase == next_state.phase {
                            t.root_idx = child_idx;
                            t.pending_auto_steps = 0;
                            next_trees.push(t);
                        }
                    } else {
                        // MCTS fast-forwarded `child.auto_steps` forced 1-action steps ahead of
                        // `next_state`; park the subtree until those forced steps execute live.
                        t.root_idx = child_idx;
                        t.pending_auto_steps = child.auto_steps;
                        next_trees.push(t);
                    }
                }
            }
            self.trees = next_trees;
            self.last_actor = Some(pid);
            self.last_turn = next_state.turn;
            self.last_draw_len = next_state.draw_pile.len();
            self.last_discard_len = next_state.discard_pile.len();
            self.last_goals = next_goals;
        } else {
            self.clear();
        }
    }

    pub(super) fn store_trees(
        &mut self,
        trees: Vec<CachedTree>,
        root_state: &GameState,
        root_actor: PlayerId,
    ) {
        self.trees = trees;
        self.last_actor = Some(root_actor);
        self.last_turn = root_state.turn;
        self.last_draw_len = root_state.draw_pile.len();
        self.last_discard_len = root_state.discard_pile.len();
        self.last_goals = capture_all_goals(root_state);
    }

    fn matches_state(&self, state: &GameState, actor: PlayerId) -> bool {
        !self.trees.is_empty()
            && self.last_actor == Some(actor)
            && self.last_turn == state.turn
            && self.last_draw_len == state.draw_pile.len()
            && self.last_discard_len == state.discard_pile.len()
            && self.last_goals == capture_all_goals(state)
    }

    /// Non-destructive peek for cached root evaluation metadata (`actions, ego_v, logits, priors`)
    /// so forced 1-action roots can never accidentally destroy parked subtrees.
    #[allow(clippy::type_complexity)]
    pub(super) fn peek_cached_root_eval(
        &self,
        root_state: &GameState,
        root_actor: PlayerId,
    ) -> Option<(Vec<GameAction>, [f32; MAX_PLAYERS], Vec<f32>, Vec<f32>)> {
        if !self.matches_state(root_state, root_actor) {
            return None;
        }
        self.trees.iter().find_map(|ct| {
            if ct.pending_auto_steps != 0 {
                return None;
            }
            let r = &ct.nodes[ct.root_idx];
            if r.expanded
                && !r.noised_priors
                && !r.actions.is_empty()
                && r.logits.len() == r.actions.len()
                && r.priors.len() == r.actions.len()
                && public_and_actor_state_eq(&r.state, root_state, root_actor)
            {
                Some((
                    r.actions.clone(),
                    r.eval_ego_v,
                    r.logits.clone(),
                    r.priors.clone(),
                ))
            } else {
                None
            }
        })
    }

    /// Consumes matching ready (`pending_auto_steps == 0`) subtrees for a real multi-action search.
    pub(super) fn take_matching_trees(
        &mut self,
        root_state: &GameState,
        root_actor: PlayerId,
    ) -> Vec<CachedTree> {
        if self.matches_state(root_state, root_actor) {
            std::mem::take(&mut self.trees)
                .into_iter()
                .filter(|ct| {
                    ct.pending_auto_steps == 0
                        && public_and_actor_state_eq(
                            &ct.nodes[ct.root_idx].state,
                            root_state,
                            root_actor,
                        )
                })
                .collect()
        } else {
            self.clear();
            Vec::new()
        }
    }
}

/// Checks exact equality of all public state + `actor`'s private hand between a cached
/// determinized MCTS node and the live `root_state` (~50ns, catches opponent goal swaps,
/// board rotations, sanctuary/ward flags, sudden death, overdrive reshuffles, and market state).
#[inline]
fn public_and_actor_state_eq(a: &GameState, b: &GameState, actor: PlayerId) -> bool {
    if a.phase != b.phase
        || a.turn != b.turn
        || a.active_player_index != b.active_player_index
        || a.sudden_death != b.sudden_death
        || a.turn_moved != b.turn_moved
        || a.turn_played_card != b.turn_played_card
        || a.turn_used_avatar != b.turn_used_avatar
        || a.pending_hand_trim != b.pending_hand_trim
        || a.bonus_move_steps != b.bonus_move_steps
        || a.turn_start_score != b.turn_start_score
        || a.turn_raw_score_delta != b.turn_raw_score_delta
        || a.turn_scored_positive != b.turn_scored_positive
        || a.move_start_had_safe_path != b.move_start_had_safe_path
        || a.move_start_had_safe_neg_path != b.move_start_had_safe_neg_path
        || a.draw_pile.len() != b.draw_pile.len()
        || a.discard_pile.len() != b.discard_pile.len()
        || a.telemetry.reshuffles != b.telemetry.reshuffles
        || a.telemetry.armageddons != b.telemetry.armageddons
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
            || pa.last_score_change_turn != pb.last_score_change_turn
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

/// Root Determinization (ISMCTS): shuffles all cards hidden from `root_actor`
/// (the draw pile + every opponent's hand) while preserving all public information
/// (board, discard pile, all public Goal cards, scores, explorers, and `root_actor`'s own hand).
pub fn determinize_hidden_info(
    state: &GameState,
    root_actor: PlayerId,
    rng_state: &mut u32,
) -> GameState {
    let mut det = state.clone();
    let mut hidden_pool = Vec::with_capacity(det.draw_pile.len() + 25);
    hidden_pool.extend_from_slice(&det.draw_pile);
    for p in &det.players {
        if p.id != root_actor {
            hidden_pool.extend_from_slice(&p.hand);
        }
    }
    shuffle_in_place(&mut hidden_pool, rng_state);

    let mut cursor = 0usize;
    for p in &mut det.players {
        if p.id != root_actor {
            let hlen = p.hand.len();
            p.hand.clear();
            p.hand
                .extend_from_slice(&hidden_pool[cursor..cursor + hlen]);
            cursor += hlen;
        }
    }
    det.draw_pile.clear();
    det.draw_pile.extend_from_slice(&hidden_pool[cursor..]);
    let (ns, _) = next_rng(*rng_state);
    *rng_state = ns;
    det.rng_state = ns;
    det
}

#[inline]
pub fn terminal_outcome(state: &GameState) -> Option<[f32; MAX_PLAYERS]> {
    let GamePhase::GameOver { winner_ids, .. } = &state.phase else {
        return None;
    };
    let n = state.players.len();
    let mut vals = [0.0f32; MAX_PLAYERS];
    if winner_ids.is_empty() {
        let eq = 1.0 / (n as f32);
        for v in vals.iter_mut().take(n) {
            *v = eq;
        }
    } else {
        let share = 1.0 / (winner_ids.len() as f32);
        for &wid in winner_ids {
            vals[wid as usize] = share;
        }
    }
    Some(vals)
}

#[inline]
pub(super) fn ego_to_abs(
    ego: &[f32; MAX_PLAYERS],
    actor_id: PlayerId,
    n: usize,
) -> [f32; MAX_PLAYERS] {
    let mut abs = [0.0f32; MAX_PLAYERS];
    for (rel, &val) in ego.iter().take(n).enumerate() {
        let pid = (actor_id as usize + rel) % n;
        abs[pid] = val;
    }
    abs
}

#[inline]
pub fn abs_to_ego(abs: &[f32; MAX_PLAYERS], actor_id: PlayerId, n: usize) -> [f32; MAX_PLAYERS] {
    let mut ego = [0.0f32; MAX_PLAYERS];
    for (rel, slot) in ego.iter_mut().take(n).enumerate() {
        let pid = (actor_id as usize + rel) % n;
        *slot = abs[pid];
    }
    ego
}

#[inline]
pub(super) fn actor_val_sum(is_twin: bool, value_sum: &[f32; MAX_PLAYERS], actor: usize) -> f32 {
    if is_twin {
        value_sum[actor] + value_sum[actor ^ 2]
    } else {
        value_sum[actor]
    }
}

#[inline]
pub(super) fn ego_team_val(is_twin: bool, ego_v: &[f32; MAX_PLAYERS]) -> f32 {
    if is_twin {
        ego_v[0] + ego_v[2]
    } else {
        ego_v[0]
    }
}
