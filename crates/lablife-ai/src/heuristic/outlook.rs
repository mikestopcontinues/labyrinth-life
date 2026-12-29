use super::eval::count_board_goal_matches;
use lablife_rules::engine::shares_power_with_goal;
use lablife_rules::graph::{
    BoardOverlay, BoardOverlay2, HexFootprint, StepOutcome, step_explorer_with_overlay2_known,
};
use lablife_rules::types::{
    CommandMode, ExplorerState, FreshHexMode, GamePhase, GameState, HazardMoveMode, HexCoord,
    PlayerId, PlaymatSpec, Power, VoidBehavior,
};

/// Measures how many safe steps (`0..=max_steps`) an explorer can advance without hitting
/// a dead-end or void along their best branch.
pub fn measure_safe_runway(state: &GameState, explorer: ExplorerState, max_steps: u8) -> u8 {
    measure_safe_runway_with_overlay(state, explorer, max_steps, None, None)
}

/// Overlay- and footprint-aware variant of `measure_safe_runway`.
pub fn measure_safe_runway_with_overlay(
    state: &GameState,
    explorer: ExplorerState,
    max_steps: u8,
    overlay: Option<BoardOverlay>,
    footprint: Option<&mut HexFootprint>,
) -> u8 {
    measure_safe_runway_with_overlay2(
        state,
        explorer,
        max_steps,
        BoardOverlay2::from_single(overlay),
        footprint,
    )
}

/// 2-slot overlay variant of `measure_safe_runway`.
pub fn measure_safe_runway_with_overlay2(
    state: &GameState,
    explorer: ExplorerState,
    max_steps: u8,
    overlay: BoardOverlay2,
    footprint: Option<&mut HexFootprint>,
) -> u8 {
    let playmat_radius = state.ruleset.effective_playmat_spec();
    measure_safe_runway_inner(
        state,
        explorer,
        max_steps,
        playmat_radius,
        overlay,
        footprint,
        false,
    )
}

fn measure_safe_runway_inner(
    state: &GameState,
    explorer: ExplorerState,
    max_steps: u8,
    playmat_radius: Option<PlaymatSpec>,
    overlay: BoardOverlay2,
    mut footprint: Option<&mut HexFootprint>,
    coord_known_present: bool,
) -> u8 {
    if max_steps == 0 {
        return 0;
    }
    match step_explorer_with_overlay2_known(
        &state.board,
        &state.cards,
        explorer,
        playmat_radius,
        overlay,
        footprint.as_deref_mut(),
        coord_known_present,
    ) {
        StepOutcome::DeadEnd | StepOutcome::Void => 0,
        StepOutcome::Move { next, .. } => {
            1 + measure_safe_runway_inner(
                state,
                next,
                max_steps - 1,
                playmat_radius,
                overlay,
                footprint,
                true,
            )
        }
        StepOutcome::Choice { options } => {
            let a = measure_safe_runway_inner(
                state,
                options[0].next,
                max_steps - 1,
                playmat_radius,
                overlay,
                footprint.as_deref_mut(),
                true,
            );
            let b = measure_safe_runway_inner(
                state,
                options[1].next,
                max_steps - 1,
                playmat_radius,
                overlay,
                footprint,
                true,
            );
            1 + a.max(b)
        }
    }
}

/// Precomputed invariant parameters for a single `evaluate_move_outlook` traversal so recursive
/// nodes never recompute ward/shield/playmat/scoring flags.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy)]
struct OutlookCtx {
    player_id: PlayerId,
    playmat_radius: Option<PlaymatSpec>,
    maximize: bool,
    post_move_runway_steps: u8,
    ricochet_wall: bool,
    ricochet_void: bool,
    fresh_hex: bool,
    initial_scored: HexFootprint,
    match_pts: f32,
    mismatch_pts: f32,
    dead_end_pts: f32,
    void_pts: f32,
    void_behavior: VoidBehavior,
    overlay: BoardOverlay2,
    board_goal_matches: Option<u32>,
}

fn collect_initial_scored(
    state: &GameState,
    scorer_id: PlayerId,
    mid_turn_for_player: bool,
    start_coord: Option<HexCoord>,
) -> HexFootprint {
    let mut initial_scored = HexFootprint::new();
    if state.ruleset.fresh_hex_mode == FreshHexMode::Off {
        return initial_scored;
    }
    if mid_turn_for_player {
        for &(pid, c) in &state.turn_scored_coords {
            if pid == scorer_id {
                initial_scored.record(c);
            }
        }
    } else if state.ruleset.fresh_hex_mode == FreshHexMode::ExcludeTurnStart
        && let Some(c) = start_coord
    {
        initial_scored.record(c);
    }
    initial_scored
}

impl OutlookCtx {
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn build(
        state: &GameState,
        scorer_id: PlayerId,
        shielded: bool,
        maximize: bool,
        post_move_runway_steps: u8,
        initial_scored: HexFootprint,
        void_behavior: VoidBehavior,
        overlay: BoardOverlay2,
        board_goal_matches: Option<u32>,
    ) -> Self {
        let rs = &state.ruleset;
        let clamp_neg = |v: i16| if shielded && v < 0 { 0.0 } else { v as f32 };
        Self {
            player_id: scorer_id,
            playmat_radius: rs.effective_playmat_spec(),
            maximize,
            post_move_runway_steps,
            ricochet_wall: matches!(
                rs.hazard_move_mode,
                HazardMoveMode::Ricochet | HazardMoveMode::RicochetWallsStopVoid
            ),
            ricochet_void: rs.hazard_move_mode == HazardMoveMode::Ricochet,
            fresh_hex: rs.fresh_hex_mode != FreshHexMode::Off,
            initial_scored,
            match_pts: state.effective_match_points() as f32,
            mismatch_pts: clamp_neg(rs.mismatch_points),
            dead_end_pts: clamp_neg(rs.dead_end_penalty),
            void_pts: clamp_neg(rs.void_points),
            void_behavior,
            overlay,
            board_goal_matches,
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn new(
        state: &GameState,
        player_id: PlayerId,
        explorer: ExplorerState,
        maximize: bool,
        post_move_runway_steps: u8,
        overlay: BoardOverlay2,
        board_goal_matches: Option<u32>,
    ) -> Self {
        let in_command_move = matches!(
            &state.phase,
            GamePhase::Move(mv)
                if mv.target_player_id == player_id && player_id != state.active_player_index
        );
        let is_hijack = in_command_move && state.ruleset.command_mode == CommandMode::HijackScore;
        let scorer_id = if is_hijack {
            state.active_player_index
        } else {
            player_id
        };
        let shielded = (in_command_move
            && state.ruleset.command_mode == CommandMode::PositionalOnly)
            || lablife_rules::engine::is_player_warded(state, scorer_id);
        let mid_turn = matches!(&state.phase, GamePhase::Move(mv) if mv.target_player_id == player_id)
            || (scorer_id == state.active_player_index
                && (!state.turn_moved
                    || matches!(
                        &state.phase,
                        GamePhase::ResolvePower { pending, .. } if pending.power == Power::Gusto
                    )));
        let initial_scored =
            collect_initial_scored(state, scorer_id, mid_turn, Some(explorer.pos.coord));
        Self::build(
            state,
            scorer_id,
            shielded,
            maximize,
            if is_hijack { 0 } else { post_move_runway_steps },
            initial_scored,
            if is_hijack {
                VoidBehavior::KeepGoal
            } else {
                state.ruleset.void_behavior
            },
            overlay,
            board_goal_matches,
        )
    }

    #[inline]
    fn for_hijack(state: &GameState, caster_id: PlayerId) -> Self {
        let shielded = lablife_rules::engine::is_player_warded(state, caster_id);
        let initial_scored = collect_initial_scored(state, caster_id, true, None);
        Self::build(
            state,
            caster_id,
            shielded,
            true,
            0,
            initial_scored,
            VoidBehavior::KeepGoal,
            BoardOverlay2::None,
            None,
        )
    }
}

/// Evaluates caster's immediate scoring outlook when hijacking `victim_explorer` for `steps`
/// under `CommandMode::HijackScore` (scored against `caster_id`'s goal, no void goal-swap).
pub fn evaluate_hijack_command_outlook(
    state: &GameState,
    caster_id: PlayerId,
    victim_explorer: ExplorerState,
    steps: u8,
) -> f32 {
    let ctx = OutlookCtx::for_hijack(state, caster_id);
    run_outlook_with_optional_tls_memo(state, &ctx, victim_explorer, steps, None).0
}

/// Evaluates immediate movement value (0..=steps) PLUS post-move safe runway bonus.
pub fn evaluate_move_outlook(
    state: &GameState,
    player_id: PlayerId,
    explorer: ExplorerState,
    steps: u8,
    maximize: bool,
    post_move_runway_steps: u8,
) -> f32 {
    evaluate_move_outlook_and_runway_with_overlay2(
        state,
        player_id,
        explorer,
        steps,
        maximize,
        post_move_runway_steps,
        BoardOverlay2::None,
        None,
        None,
    )
    .0
}

/// Zero-clone overlay & footprint-recording variant of `evaluate_move_outlook`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_move_outlook_with_overlay(
    state: &GameState,
    player_id: PlayerId,
    explorer: ExplorerState,
    steps: u8,
    maximize: bool,
    post_move_runway_steps: u8,
    overlay: Option<BoardOverlay>,
    board_goal_matches: Option<u32>,
    footprint: Option<&mut HexFootprint>,
) -> f32 {
    evaluate_move_outlook_and_runway_with_overlay2(
        state,
        player_id,
        explorer,
        steps,
        maximize,
        post_move_runway_steps,
        BoardOverlay2::from_single(overlay),
        board_goal_matches,
        footprint,
    )
    .0
}

/// Generation-stamped 128-slot stack-resident DP memo table reused across all action/player
/// outlook evaluations in one leaf (`reset()` is a 1-cycle integer increment — zero `memset`!).
pub struct OutlookMemo {
    epoch: u32,
    slots: [(u32, u64, u64, f32, u8); 128],
}

impl Default for OutlookMemo {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl OutlookMemo {
    #[inline]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            epoch: 1,
            slots: [(0, 0, 0, 0.0, 0); 128],
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            for s in &mut self.slots {
                s.0 = 0;
            }
            self.epoch = 1;
        }
    }
}

/// Inserts a newly scored hex grid slot (`0..576`) into a sorted 4×10-bit bijective `u64` pack
/// (returns `u64::MAX` sentinel if out-of-grid or `> 4` distinct fresh matches in one move).
#[inline]
fn pack_fresh_scored_slot(pack: u64, coord: HexCoord) -> u64 {
    if pack == u64::MAX {
        return u64::MAX;
    }
    let Some(slot_u) = lablife_rules::types::board_grid_slot(coord) else {
        return u64::MAX;
    };
    let slot = (slot_u as u64) + 1;
    let mut vals = [
        pack & 0x3FF,
        (pack >> 10) & 0x3FF,
        (pack >> 20) & 0x3FF,
        (pack >> 30) & 0x3FF,
    ];
    let mut len = 0usize;
    while len < 4 && vals[len] != 0 {
        if vals[len] == slot {
            return pack;
        }
        len += 1;
    }
    if len == 4 {
        return u64::MAX;
    }
    vals[len] = slot;
    len += 1;
    let mut i = len - 1;
    while i > 0 && vals[i] < vals[i - 1] {
        vals.swap(i, i - 1);
        i -= 1;
    }
    vals[0] | (vals[1] << 10) | (vals[2] << 20) | (vals[3] << 30)
}

/// Bijective 48-bit key packing `(explorer, steps, goal_invalidated, coord_known_present)`.
#[inline]
const fn pack_outlook_key(
    explorer: ExplorerState,
    steps: u8,
    goal_invalidated: bool,
    coord_known_present: bool,
) -> u64 {
    (1u64 << 63)
        | ((explorer.pos.coord.q as u16) as u64)
        | (((explorer.pos.coord.r as u16) as u64) << 16)
        | ((explorer.pos.world_edge as u64) << 32)
        | (((explorer.pos.portal as u8) as u64) << 35)
        | (((explorer.facing as u8) as u64) << 37)
        | ((steps as u64) << 38)
        | ((goal_invalidated as u64) << 46)
        | ((coord_known_present as u64) << 47)
}

#[inline]
const fn outlook_memo_slot(key: u64, scored_pack: u64) -> usize {
    (((key ^ scored_pack.rotate_left(17)).wrapping_mul(0x9e37_79b9_7f4a_7c15)) >> 57) as usize
}

thread_local! {
    static OUTLOOK_MEMO_TLS: std::cell::RefCell<OutlookMemo> =
        const { std::cell::RefCell::new(OutlookMemo::new()) };
}

#[inline]
fn run_outlook_with_optional_tls_memo(
    state: &GameState,
    ctx: &OutlookCtx,
    explorer: ExplorerState,
    steps: u8,
    footprint: Option<&mut HexFootprint>,
) -> (f32, u8) {
    if footprint.is_none() && steps >= 3 {
        OUTLOOK_MEMO_TLS.with(|cell| {
            let mut memo = cell.borrow_mut();
            memo.reset();
            OutlookWalk {
                state,
                ctx,
                footprint: None,
                memo: Some(&mut memo),
            }
            .step(explorer, steps, false, &ctx.initial_scored, 0, false)
        })
    } else {
        OutlookWalk {
            state,
            ctx,
            footprint,
            memo: None,
        }
        .step(explorer, steps, false, &ctx.initial_scored, 0, false)
    }
}

/// Fused single-traversal computation returning `(outlook, safe_runway)` simultaneously with
/// bit-for-bit parity against separate `evaluate_move_outlook` + `measure_safe_runway` calls.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_move_outlook_and_runway_with_overlay2(
    state: &GameState,
    player_id: PlayerId,
    explorer: ExplorerState,
    steps: u8,
    maximize: bool,
    post_move_runway_steps: u8,
    overlay: BoardOverlay2,
    board_goal_matches: Option<u32>,
    footprint: Option<&mut HexFootprint>,
) -> (f32, u8) {
    let ctx = OutlookCtx::new(
        state,
        player_id,
        explorer,
        maximize,
        post_move_runway_steps,
        overlay,
        board_goal_matches,
    );
    run_outlook_with_optional_tls_memo(state, &ctx, explorer, steps, footprint)
}

/// Zero-memset reusable-memo variant for tight action-encoding loops (`encode_actions_with_ctx`).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_move_outlook_and_runway_with_overlay2_memo(
    state: &GameState,
    player_id: PlayerId,
    explorer: ExplorerState,
    steps: u8,
    maximize: bool,
    post_move_runway_steps: u8,
    overlay: BoardOverlay2,
    board_goal_matches: Option<u32>,
    memo: &mut OutlookMemo,
) -> (f32, u8) {
    let ctx = OutlookCtx::new(
        state,
        player_id,
        explorer,
        maximize,
        post_move_runway_steps,
        overlay,
        board_goal_matches,
    );
    let use_memo = steps >= 3;
    if use_memo {
        memo.reset();
    }
    OutlookWalk {
        state,
        ctx: &ctx,
        footprint: None,
        memo: use_memo.then_some(memo),
    }
    .step(explorer, steps, false, &ctx.initial_scored, 0, false)
}

struct OutlookWalk<'a, 'b> {
    state: &'a GameState,
    ctx: &'a OutlookCtx,
    footprint: Option<&'b mut HexFootprint>,
    memo: Option<&'b mut OutlookMemo>,
}

impl OutlookWalk<'_, '_> {
    #[inline]
    fn eval_entered_hex(
        &self,
        goal_invalidated: bool,
        scored: &HexFootprint,
        c_opt: Option<HexCoord>,
    ) -> (f32, Option<HexCoord>) {
        let Some(c) = c_opt else {
            return (0.0, None);
        };
        let Some((cid, _)) = self.ctx.overlay.resolve(&self.state.board, c) else {
            return (0.0, None);
        };
        if goal_invalidated {
            if self.ctx.fresh_hex && scored.contains(c) {
                (0.7647 * self.ctx.mismatch_pts, None)
            } else {
                (
                    0.2353 * self.ctx.match_pts + 0.7647 * self.ctx.mismatch_pts,
                    None,
                )
            }
        } else if shares_power_with_goal(
            self.state,
            &self.state.players[self.ctx.player_id as usize],
            cid,
        ) {
            if self.ctx.fresh_hex && scored.contains(c) {
                (0.0, None)
            } else if self.ctx.fresh_hex {
                (self.ctx.match_pts, Some(c))
            } else {
                (self.ctx.match_pts, None)
            }
        } else {
            (self.ctx.mismatch_pts, None)
        }
    }

    #[inline]
    fn eval_move_branch(
        &mut self,
        next: ExplorerState,
        entered_coord: Option<HexCoord>,
        rem_steps: u8,
        goal_invalidated: bool,
        scored: &HexFootprint,
        scored_pack: u64,
    ) -> (f32, u8) {
        let (gain, newly_scored) = self.eval_entered_hex(goal_invalidated, scored, entered_coord);
        let (sub_out, sub_rw) = if let Some(sc) = newly_scored {
            let mut next_scored = *scored;
            next_scored.record(sc);
            let next_pack = pack_fresh_scored_slot(scored_pack, sc);
            self.step(
                next,
                rem_steps,
                goal_invalidated,
                &next_scored,
                next_pack,
                true,
            )
        } else {
            self.step(next, rem_steps, goal_invalidated, scored, scored_pack, true)
        };
        (gain + sub_out, sub_rw)
    }

    fn step(
        &mut self,
        explorer: ExplorerState,
        steps: u8,
        goal_invalidated: bool,
        scored: &HexFootprint,
        scored_pack: u64,
        coord_known_present: bool,
    ) -> (f32, u8) {
        if steps == 0 {
            if self.ctx.post_move_runway_steps == 0 {
                return (0.0, 0);
            }
            let runway = measure_safe_runway_inner(
                self.state,
                explorer,
                self.ctx.post_move_runway_steps,
                self.ctx.playmat_radius,
                self.ctx.overlay,
                self.footprint.as_deref_mut(),
                coord_known_present,
            ) as f32;
            let safety_ratio = runway / (self.ctx.post_move_runway_steps as f32);
            let hazard_penalty = if runway < 2.0 {
                -1.45
            } else if runway < 4.0 {
                -0.55
            } else {
                0.0
            };
            return (safety_ratio * 1.15 + hazard_penalty, 0);
        }

        let memo_key = if steps >= 2 && scored_pack != u64::MAX && self.memo.is_some() {
            let k = pack_outlook_key(explorer, steps, goal_invalidated, coord_known_present);
            if let Some(table) = self.memo.as_deref() {
                let entry = table.slots[outlook_memo_slot(k, scored_pack)];
                if entry.0 == table.epoch && entry.1 == k && entry.2 == scored_pack {
                    return (entry.3, entry.4);
                }
            }
            k
        } else {
            0
        };

        let flipped = ExplorerState {
            pos: explorer.pos,
            facing: explorer.facing.flip(),
        };
        let res = match step_explorer_with_overlay2_known(
            &self.state.board,
            &self.state.cards,
            explorer,
            self.ctx.playmat_radius,
            self.ctx.overlay,
            self.footprint.as_deref_mut(),
            coord_known_present,
        ) {
            StepOutcome::DeadEnd => {
                let rem = if self.ctx.ricochet_wall && steps > 1 {
                    steps - 1
                } else {
                    0
                };
                let (after, _) =
                    self.step(flipped, rem, goal_invalidated, scored, scored_pack, true);
                let tempo_pen = if self.ctx.ricochet_wall {
                    0.0
                } else {
                    -0.50 - 0.22 * (steps.saturating_sub(1) as f32)
                };
                (self.ctx.dead_end_pts + tempo_pen + after, 0)
            }
            StepOutcome::Void => {
                let goal_ev =
                    if goal_invalidated || self.ctx.void_behavior == VoidBehavior::KeepGoal {
                        0.0
                    } else {
                        let player = &self.state.players[self.ctx.player_id as usize];
                        let gm = self
                            .ctx
                            .board_goal_matches
                            .unwrap_or_else(|| count_board_goal_matches(self.state, player));
                        match self.ctx.void_behavior {
                            VoidBehavior::KeepGoal => 0.0,
                            VoidBehavior::OptionalSwap => {
                                if gm <= 1 {
                                    0.25
                                } else {
                                    0.0
                                }
                            }
                            VoidBehavior::ReplaceGoal => {
                                if gm <= 1 {
                                    0.25
                                } else {
                                    -0.85
                                }
                            }
                        }
                    };
                let next_invalid =
                    goal_invalidated || self.ctx.void_behavior == VoidBehavior::ReplaceGoal;
                let rem = if self.ctx.ricochet_void && steps > 1 {
                    steps - 1
                } else {
                    0
                };
                let (after, _) = self.step(
                    flipped,
                    rem,
                    next_invalid,
                    scored,
                    scored_pack,
                    coord_known_present,
                );
                let tempo_pen = if self.ctx.ricochet_void {
                    0.0
                } else {
                    -0.22 * (steps.saturating_sub(1) as f32)
                };
                (self.ctx.void_pts + goal_ev + tempo_pen + after, 0)
            }
            StepOutcome::Move {
                next,
                entered_coord,
            } => {
                let (total, sub_rw) = self.eval_move_branch(
                    next,
                    entered_coord,
                    steps - 1,
                    goal_invalidated,
                    scored,
                    scored_pack,
                );
                (total, 1 + sub_rw)
            }
            StepOutcome::Choice { options } => {
                let mut best_out = if self.ctx.maximize {
                    f32::NEG_INFINITY
                } else {
                    f32::INFINITY
                };
                let mut best_rw = 0u8;
                for opt in options {
                    let (total, sub_rw) = self.eval_move_branch(
                        opt.next,
                        opt.entered_coord,
                        steps - 1,
                        goal_invalidated,
                        scored,
                        scored_pack,
                    );
                    if (self.ctx.maximize && total > best_out)
                        || (!self.ctx.maximize && total < best_out)
                    {
                        best_out = total;
                    }
                    best_rw = best_rw.max(sub_rw);
                }
                (best_out, 1 + best_rw)
            }
        };
        if memo_key != 0
            && let Some(table) = self.memo.as_deref_mut()
        {
            let epoch = table.epoch;
            table.slots[outlook_memo_slot(memo_key, scored_pack)] =
                (epoch, memo_key, scored_pack, res.0, res.1);
        }
        res
    }
}
