use super::outlook_walk::OutlookWalk;
use lablife_rules::graph::{
    BoardOverlay, BoardOverlay2, HexFootprint, StepOutcome, step_explorer_with_overlay2_known,
};
use lablife_rules::types::{
    CommandMode, DEAD_END_PENALTY, ExplorerState, FreshHexMode, GamePhase, GameState,
    HazardMoveMode, MATCH_POINTS, MISMATCH_POINTS, PlayerId, PlaymatSpec, Power, VOID_PENALTY,
};

pub fn measure_safe_runway(state: &GameState, explorer: ExplorerState, max_steps: u8) -> u8 {
    measure_safe_runway_with_overlay(state, explorer, max_steps, None, None)
}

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

pub fn measure_safe_runway_with_overlay2(
    state: &GameState,
    explorer: ExplorerState,
    max_steps: u8,
    overlay: BoardOverlay2,
    footprint: Option<&mut HexFootprint>,
) -> u8 {
    measure_safe_runway_inner(
        state,
        explorer,
        max_steps,
        state.effective_playmat_spec(),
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

#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy)]
pub(super) struct OutlookCtx {
    pub(super) player_id: PlayerId,
    pub(super) playmat_radius: Option<PlaymatSpec>,
    pub(super) maximize: bool,
    pub(super) post_move_runway_steps: u8,
    pub(super) ricochet: bool,
    pub(super) fresh_hex: bool,
    pub(super) initial_scored: HexFootprint,
    pub(super) match_pts: f32,
    pub(super) mismatch_pts: f32,
    pub(super) dead_end_pts: f32,
    pub(super) void_pts: f32,
    pub(super) is_hijack: bool,
    pub(super) overlay: BoardOverlay2,
    pub(super) board_goal_matches: Option<u32>,
}

fn collect_initial_scored(
    state: &GameState,
    scorer_id: PlayerId,
    mid_turn_for_player: bool,
) -> HexFootprint {
    let mut initial_scored = HexFootprint::new();
    if state.ruleset.fresh_hex == FreshHexMode::Off || !mid_turn_for_player {
        return initial_scored;
    }
    for &(pid, c) in &state.turn_scored_coords {
        if pid == scorer_id {
            initial_scored.record(c);
        }
    }
    initial_scored
}

impl OutlookCtx {
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn build(
        state: &GameState,
        scorer_id: PlayerId,
        maximize: bool,
        post_move_runway_steps: u8,
        initial_scored: HexFootprint,
        is_hijack: bool,
        overlay: BoardOverlay2,
        board_goal_matches: Option<u32>,
    ) -> Self {
        let rs = &state.ruleset;
        Self {
            player_id: scorer_id,
            playmat_radius: state.effective_playmat_spec(),
            maximize,
            post_move_runway_steps,
            ricochet: rs.hazard_move == HazardMoveMode::Ricochet,
            fresh_hex: rs.fresh_hex != FreshHexMode::Off,
            initial_scored,
            match_pts: MATCH_POINTS as f32,
            mismatch_pts: MISMATCH_POINTS as f32,
            dead_end_pts: DEAD_END_PENALTY as f32,
            void_pts: VOID_PENALTY as f32,
            is_hijack,
            overlay,
            board_goal_matches,
        }
    }

    #[inline]
    fn new(
        state: &GameState,
        player_id: PlayerId,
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
        let is_hijack = in_command_move && state.ruleset.command == CommandMode::Hijack3;
        let scorer_id = if is_hijack {
            state.active_player_index
        } else {
            player_id
        };
        let mid_turn = matches!(&state.phase, GamePhase::Move(mv) if mv.target_player_id == player_id)
            || (scorer_id == state.active_player_index
                && (!state.turn_moved
                    || matches!(
                        &state.phase,
                        GamePhase::ResolvePower { pending, .. } if pending.power == Power::Gusto
                    )));
        let initial_scored = collect_initial_scored(state, scorer_id, mid_turn);
        Self::build(
            state,
            scorer_id,
            maximize,
            if is_hijack { 0 } else { post_move_runway_steps },
            initial_scored,
            is_hijack,
            overlay,
            board_goal_matches,
        )
    }

    #[inline]
    fn for_hijack(state: &GameState, caster_id: PlayerId) -> Self {
        let initial_scored = collect_initial_scored(state, caster_id, true);
        Self::build(
            state,
            caster_id,
            true,
            0,
            initial_scored,
            true,
            BoardOverlay2::None,
            None,
        )
    }
}

pub fn evaluate_hijack_command_outlook(
    state: &GameState,
    caster_id: PlayerId,
    victim_explorer: ExplorerState,
    steps: u8,
) -> f32 {
    let ctx = OutlookCtx::for_hijack(state, caster_id);
    run_outlook_with_optional_tls_memo(state, &ctx, victim_explorer, steps, None).0
}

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
        maximize,
        post_move_runway_steps,
        overlay,
        board_goal_matches,
    );
    run_outlook_with_optional_tls_memo(state, &ctx, explorer, steps, footprint)
}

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
