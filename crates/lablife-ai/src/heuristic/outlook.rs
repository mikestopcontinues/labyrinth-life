use super::outlook_walk::OutlookWalk;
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

pub(super) fn measure_safe_runway_inner(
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
pub(super) struct OutlookCtx {
    pub(super) player_id: PlayerId,
    pub(super) playmat_radius: Option<PlaymatSpec>,
    pub(super) maximize: bool,
    pub(super) post_move_runway_steps: u8,
    pub(super) ricochet_wall: bool,
    pub(super) ricochet_void: bool,
    pub(super) fresh_hex: bool,
    pub(super) initial_scored: HexFootprint,
    pub(super) match_pts: f32,
    pub(super) mismatch_pts: f32,
    pub(super) dead_end_pts: f32,
    pub(super) void_pts: f32,
    pub(super) void_behavior: VoidBehavior,
    pub(super) overlay: BoardOverlay2,
    pub(super) board_goal_matches: Option<u32>,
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
    pub(super) epoch: u32,
    pub(super) slots: [(u32, u64, u64, f32, u8); 128],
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
