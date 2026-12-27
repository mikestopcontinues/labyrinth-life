use lablife_core::next_rng;
use lablife_rules::engine::{
    apply_action, get_acting_player_index, get_legal_actions, shares_power_with_goal,
};
use lablife_rules::graph::{
    BoardOverlay, BoardOverlay2, HexFootprint, StepOutcome, step_explorer_with_overlay2_known,
};
use lablife_rules::hex::hex_distance;
use lablife_rules::types::{
    CommandMode, ExplorerState, FreshHexMode, GameAction, GamePhase, GameState, GoalSwapMode,
    HazardMoveMode, HexCoord, PlayerId, PlayerState, PlaymatSpec, Power, VoidBehavior,
};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiDifficulty {
    Easy,
    Medium,
    Hard,
}

#[inline]
pub fn power_base_utility(power: Power) -> f32 {
    match power {
        Power::Gusto => 4.2,
        Power::Stealth => 4.0,
        Power::Greed => 3.8,
        Power::Command => 3.4,
        Power::Curiosity => 2.8,
        Power::Charm => 2.6,
        Power::Brawn => 2.4,
        Power::Logic => 2.3,
        Power::Creativity => 2.2,
        Power::Lust => 2.1,
        Power::Faith => 2.0,
        Power::Wit => 1.9,
        Power::Deviance => 1.7,
        Power::Philosophy => 1.6,
        Power::KnowHow => 1.4,
        Power::Luck => 1.2,
    }
}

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

impl OutlookCtx {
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
        let is_hijack_command = in_command_move && state.ruleset.command_mode == CommandMode::HijackScore;
        let scorer_id = if is_hijack_command {
            state.active_player_index
        } else {
            player_id
        };
        let shielded =
            (in_command_move && state.ruleset.command_mode == CommandMode::PositionalOnly)
                || lablife_rules::engine::is_player_warded(state, scorer_id);
        let ricochet_wall = matches!(
            state.ruleset.hazard_move_mode,
            HazardMoveMode::Ricochet | HazardMoveMode::RicochetWallsStopVoid
        );
        let ricochet_void = state.ruleset.hazard_move_mode == HazardMoveMode::Ricochet;
        let fresh_hex = state.ruleset.fresh_hex_mode != FreshHexMode::Off;
        let mut initial_scored = HexFootprint::new();
        if fresh_hex {
            let mid_turn_for_player = matches!(
                &state.phase,
                GamePhase::Move(mv) if mv.target_player_id == player_id
            ) || (scorer_id == state.active_player_index
                && (!state.turn_moved
                    || matches!(
                        &state.phase,
                        GamePhase::ResolvePower { pending, .. } if pending.power == Power::Gusto
                    )));
            if mid_turn_for_player {
                for &(pid, c) in &state.turn_scored_coords {
                    if pid == scorer_id {
                        initial_scored.record(c);
                    }
                }
            } else if state.ruleset.fresh_hex_mode == FreshHexMode::ExcludeTurnStart {
                initial_scored.record(explorer.pos.coord);
            }
        }
        let match_pts = state.effective_match_points() as f32;
        let mismatch_pts = if shielded && state.ruleset.mismatch_points < 0 {
            0.0
        } else {
            state.ruleset.mismatch_points as f32
        };
        let dead_end_pts = if shielded && state.ruleset.dead_end_penalty < 0 {
            0.0
        } else {
            state.ruleset.dead_end_penalty as f32
        };
        let void_pts = if shielded && state.ruleset.void_points < 0 {
            0.0
        } else {
            state.ruleset.void_points as f32
        };
        Self {
            player_id: scorer_id,
            playmat_radius: state.ruleset.effective_playmat_spec(),
            maximize,
            post_move_runway_steps: if is_hijack_command { 0 } else { post_move_runway_steps },
            ricochet_wall,
            ricochet_void,
            fresh_hex,
            initial_scored,
            match_pts,
            mismatch_pts,
            dead_end_pts,
            void_pts,
            void_behavior: if is_hijack_command {
                VoidBehavior::KeepGoal
            } else {
                state.ruleset.void_behavior
            },
            overlay,
            board_goal_matches,
        }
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
    let shielded = lablife_rules::engine::is_player_warded(state, caster_id);
    let fresh_hex = state.ruleset.fresh_hex_mode != FreshHexMode::Off;
    let mut initial_scored = HexFootprint::new();
    if fresh_hex {
        for &(pid, c) in &state.turn_scored_coords {
            if pid == caster_id {
                initial_scored.record(c);
            }
        }
    }
    let ctx = OutlookCtx {
        player_id: caster_id,
        playmat_radius: state.ruleset.effective_playmat_spec(),
        maximize: true,
        post_move_runway_steps: 0,
        ricochet_wall: matches!(
            state.ruleset.hazard_move_mode,
            HazardMoveMode::Ricochet | HazardMoveMode::RicochetWallsStopVoid
        ),
        ricochet_void: state.ruleset.hazard_move_mode == HazardMoveMode::Ricochet,
        fresh_hex,
        initial_scored,
        match_pts: state.effective_match_points() as f32,
        mismatch_pts: if shielded && state.ruleset.mismatch_points < 0 {
            0.0
        } else {
            state.ruleset.mismatch_points as f32
        },
        dead_end_pts: if shielded && state.ruleset.dead_end_penalty < 0 {
            0.0
        } else {
            state.ruleset.dead_end_penalty as f32
        },
        void_pts: if shielded && state.ruleset.void_points < 0 {
            0.0
        } else {
            state.ruleset.void_points as f32
        },
        void_behavior: VoidBehavior::KeepGoal,
        overlay: BoardOverlay2::None,
        board_goal_matches: None,
    };
    let mut memo = OutlookMemo::new();
    evaluate_outlook_and_runway_inner(
        state,
        &ctx,
        victim_explorer,
        steps,
        false,
        &ctx.initial_scored,
        0,
        false,
        None,
        (steps >= 3).then_some(&mut memo),
    )
    .0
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
/// (returns `u64::MAX` sentinel if out-of-grid or `> 4` distinct fresh matches in one move,
/// cleanly falling back to unmemoized evaluation with 0% collision probability!).
#[inline]
fn pack_fresh_scored_slot(pack: u64, coord: HexCoord) -> u64 {
    if pack == u64::MAX {
        return u64::MAX;
    }
    let Some(slot_u) = lablife_rules::types::board_grid_slot(coord) else {
        return u64::MAX;
    };
    let slot = (slot_u as u64) + 1; // 1..=576 (0 = empty)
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
    // Insertion sort tiny <=4 array so set order is canonical!
    let mut i = len - 1;
    while i > 0 && vals[i] < vals[i - 1] {
        vals.swap(i, i - 1);
        i -= 1;
    }
    vals[0] | (vals[1] << 10) | (vals[2] << 20) | (vals[3] << 30)
}

/// Bijective 48-bit key packing `(explorer, steps, goal_invalidated, coord_known_present)` so
/// stack-resident memoization inside `evaluate_outlook_and_runway_inner` has 0% collision risk!
#[inline]
const fn pack_outlook_key(
    explorer: ExplorerState,
    steps: u8,
    goal_invalidated: bool,
    coord_known_present: bool,
) -> u64 {
    let q = (explorer.pos.coord.q as u16) as u64;
    let r = (explorer.pos.coord.r as u16) as u64;
    let edge = explorer.pos.world_edge as u64;
    let portal = (explorer.pos.portal as u8) as u64;
    let facing = (explorer.facing as u8) as u64;
    let gi = goal_invalidated as u64;
    let kp = coord_known_present as u64;
    (1u64 << 63)
        | q
        | (r << 16)
        | (edge << 32)
        | (portal << 35)
        | (facing << 37)
        | ((steps as u64) << 38)
        | (gi << 46)
        | (kp << 47)
}

#[inline]
const fn outlook_memo_slot(key: u64, scored_pack: u64) -> usize {
    (((key ^ scored_pack.rotate_left(17)).wrapping_mul(0x9e37_79b9_7f4a_7c15)) >> 57) as usize
}

thread_local! {
    static OUTLOOK_MEMO_TLS: std::cell::RefCell<OutlookMemo> =
        const { std::cell::RefCell::new(OutlookMemo::new()) };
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
    if footprint.is_none() && steps >= 3 {
        OUTLOOK_MEMO_TLS.with(|cell| {
            let mut memo = cell.borrow_mut();
            memo.reset();
            evaluate_outlook_and_runway_inner(
                state,
                &ctx,
                explorer,
                steps,
                false,
                &ctx.initial_scored,
                0,
                false,
                None,
                Some(&mut memo),
            )
        })
    } else {
        evaluate_outlook_and_runway_inner(
            state,
            &ctx,
            explorer,
            steps,
            false,
            &ctx.initial_scored,
            0,
            false,
            footprint,
            None,
        )
    }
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
    evaluate_outlook_and_runway_inner(
        state,
        &ctx,
        explorer,
        steps,
        false,
        &ctx.initial_scored,
        0,
        false,
        None,
        use_memo.then_some(memo),
    )
}

#[allow(clippy::too_many_arguments)]
fn evaluate_outlook_and_runway_inner(
    state: &GameState,
    ctx: &OutlookCtx,
    explorer: ExplorerState,
    steps: u8,
    goal_invalidated: bool,
    scored: &HexFootprint,
    scored_pack: u64,
    coord_known_present: bool,
    mut footprint: Option<&mut HexFootprint>,
    mut memo: Option<&mut OutlookMemo>,
) -> (f32, u8) {
    if steps == 0 {
        if ctx.post_move_runway_steps == 0 {
            return (0.0, 0);
        }
        let runway = measure_safe_runway_inner(
            state,
            explorer,
            ctx.post_move_runway_steps,
            ctx.playmat_radius,
            ctx.overlay,
            footprint,
            coord_known_present,
        ) as f32;
        let max_r = ctx.post_move_runway_steps as f32;
        let safety_ratio = runway / max_r;
        let hazard_penalty = if runway < 2.0 {
            -1.45
        } else if runway < 4.0 {
            -0.55
        } else {
            0.0
        };
        return (safety_ratio * 1.15 + hazard_penalty, 0);
    }

    let memo_key = if steps >= 2 && scored_pack != u64::MAX && memo.is_some() {
        let k = pack_outlook_key(explorer, steps, goal_invalidated, coord_known_present);
        if let Some(table) = memo.as_deref() {
            let entry = table.slots[outlook_memo_slot(k, scored_pack)];
            if entry.0 == table.epoch && entry.1 == k && entry.2 == scored_pack {
                return (entry.3, entry.4);
            }
        }
        k
    } else {
        0
    };

    let player = &state.players[ctx.player_id as usize];
    let eval_entered = |c_opt: Option<HexCoord>| -> (f32, Option<HexCoord>) {
        let Some(c) = c_opt else {
            return (0.0, None);
        };
        let Some((cid, _)) = ctx.overlay.resolve(&state.board, c) else {
            return (0.0, None);
        };
        if goal_invalidated {
            if ctx.fresh_hex && scored.contains(c) {
                (0.7647 * ctx.mismatch_pts, None)
            } else {
                (0.2353 * ctx.match_pts + 0.7647 * ctx.mismatch_pts, None)
            }
        } else if shares_power_with_goal(state, player, cid) {
            if ctx.fresh_hex && scored.contains(c) {
                (0.0, None)
            } else if ctx.fresh_hex {
                (ctx.match_pts, Some(c))
            } else {
                (ctx.match_pts, None)
            }
        } else {
            (ctx.mismatch_pts, None)
        }
    };
    let flipped = ExplorerState {
        pos: explorer.pos,
        facing: explorer.facing.flip(),
    };
    let res = match step_explorer_with_overlay2_known(
        &state.board,
        &state.cards,
        explorer,
        ctx.playmat_radius,
        ctx.overlay,
        footprint.as_deref_mut(),
        coord_known_present,
    ) {
        StepOutcome::DeadEnd => {
            let rem = if ctx.ricochet_wall && steps > 1 {
                steps - 1
            } else {
                0
            };
            let (after, _) = evaluate_outlook_and_runway_inner(
                state,
                ctx,
                flipped,
                rem,
                goal_invalidated,
                scored,
                scored_pack,
                true,
                footprint,
                memo.as_deref_mut(),
            );
            let tempo_pen = if ctx.ricochet_wall {
                0.0
            } else {
                -0.50 - 0.22 * (steps.saturating_sub(1) as f32)
            };
            (ctx.dead_end_pts + tempo_pen + after, 0)
        }
        StepOutcome::Void => {
            let goal_ev = if goal_invalidated {
                0.0
            } else {
                match ctx.void_behavior {
                    VoidBehavior::KeepGoal => 0.0,
                    VoidBehavior::OptionalSwap => {
                        let goal_matches = ctx
                            .board_goal_matches
                            .unwrap_or_else(|| count_board_goal_matches(state, player));
                        if goal_matches <= 1 { 0.25 } else { 0.0 }
                    }
                    VoidBehavior::ReplaceGoal => {
                        let goal_matches = ctx
                            .board_goal_matches
                            .unwrap_or_else(|| count_board_goal_matches(state, player));
                        if goal_matches <= 1 { 0.25 } else { -0.85 }
                    }
                }
            };
            let next_invalid =
                goal_invalidated || ctx.void_behavior == VoidBehavior::ReplaceGoal;
            let rem = if ctx.ricochet_void && steps > 1 {
                steps - 1
            } else {
                0
            };
            let (after, _) = evaluate_outlook_and_runway_inner(
                state,
                ctx,
                flipped,
                rem,
                next_invalid,
                scored,
                scored_pack,
                coord_known_present,
                footprint,
                memo.as_deref_mut(),
            );
            let tempo_pen = if ctx.ricochet_void {
                0.0
            } else {
                -0.22 * (steps.saturating_sub(1) as f32)
            };
            (ctx.void_pts + goal_ev + tempo_pen + after, 0)
        }
        StepOutcome::Move {
            next,
            entered_coord,
        } => {
            let (gain, newly_scored) = eval_entered(entered_coord);
            let (sub_out, sub_rw) = if let Some(sc) = newly_scored {
                let mut next_scored = *scored;
                next_scored.record(sc);
                let next_pack = pack_fresh_scored_slot(scored_pack, sc);
                evaluate_outlook_and_runway_inner(
                    state,
                    ctx,
                    next,
                    steps - 1,
                    goal_invalidated,
                    &next_scored,
                    next_pack,
                    true,
                    footprint,
                    memo.as_deref_mut(),
                )
            } else {
                evaluate_outlook_and_runway_inner(
                    state,
                    ctx,
                    next,
                    steps - 1,
                    goal_invalidated,
                    scored,
                    scored_pack,
                    true,
                    footprint,
                    memo.as_deref_mut(),
                )
            };
            (gain + sub_out, 1 + sub_rw)
        }
        StepOutcome::Choice { options } => {
            let mut best_out = if ctx.maximize {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            };
            let mut best_rw = 0u8;
            for opt in options {
                let (gain, newly_scored) = eval_entered(opt.entered_coord);
                let (sub_out, sub_rw) = if let Some(sc) = newly_scored {
                    let mut next_scored = *scored;
                    next_scored.record(sc);
                    let next_pack = pack_fresh_scored_slot(scored_pack, sc);
                    evaluate_outlook_and_runway_inner(
                        state,
                        ctx,
                        opt.next,
                        steps - 1,
                        goal_invalidated,
                        &next_scored,
                        next_pack,
                        true,
                        footprint.as_deref_mut(),
                        memo.as_deref_mut(),
                    )
                } else {
                    evaluate_outlook_and_runway_inner(
                        state,
                        ctx,
                        opt.next,
                        steps - 1,
                        goal_invalidated,
                        scored,
                        scored_pack,
                        true,
                        footprint.as_deref_mut(),
                        memo.as_deref_mut(),
                    )
                };
                let total = gain + sub_out;
                if (ctx.maximize && total > best_out) || (!ctx.maximize && total < best_out) {
                    best_out = total;
                }
                if sub_rw > best_rw {
                    best_rw = sub_rw;
                }
            }
            (best_out, 1 + best_rw)
        }
    };
    if memo_key != 0
        && let Some(table) = memo
    {
        let epoch = table.epoch;
        table.slots[outlook_memo_slot(memo_key, scored_pack)] =
            (epoch, memo_key, scored_pack, res.0, res.1);
    }
    res
}

pub fn count_board_matches_for_card(state: &GameState, goal_card_id: lablife_core::CardId) -> u32 {
    let card = state.card(goal_card_id);
    let mask = if state.ruleset.avatar_single_power_goal {
        card.powers[0].bit()
    } else {
        card.power_mask()
    };
    if mask == 0 {
        return 0;
    }
    state
        .board
        .values()
        .filter(|p| (state.card(p.card_id).power_mask() & mask) != 0)
        .count() as u32
}

pub fn count_board_goal_matches(state: &GameState, player: &PlayerState) -> u32 {
    if player.goal_card_id.is_none() {
        return 0;
    }
    state
        .board
        .values()
        .filter(|p| shares_power_with_goal(state, player, p.card_id))
        .count() as u32
}

#[inline]
pub fn opponent_threat_weight(state: &GameState, opp: &PlayerState, my_score: i16) -> f32 {
    let target = (state.target_points.max(1)) as f32;
    let progress = (opp.score.max(0) as f32 / target).clamp(0.0, 1.0);
    let lead_over_me = (opp.score - my_score).max(0) as f32;
    0.5 + progress * progress * 4.2 + lead_over_me * 0.45
}

pub fn evaluate_state_for_player(
    state: &GameState,
    player_id: PlayerId,
    difficulty: AiDifficulty,
) -> f32 {
    if let GamePhase::GameOver { winner_ids, .. } = &state.phase {
        if winner_ids.contains(&player_id) {
            let clean_win = winner_ids
                .iter()
                .all(|&w| lablife_rules::engine::is_teammate(state, w, player_id));
            return if clean_win { 10_000.0 } else { 2_000.0 };
        }
        return if winner_ids.is_empty() { -500.0 } else { -10_000.0 };
    }

    let me = &state.players[player_id as usize];
    let my_eff = lablife_rules::engine::effective_team_score(state, player_id);
    let eff_target = state.effective_target_points();
    let mut best_opp = i16::MIN;
    for p in &state.players {
        if lablife_rules::engine::is_teammate(state, p.id, player_id) {
            continue;
        }
        let opp_eff = lablife_rules::engine::effective_team_score(state, p.id);
        if opp_eff > best_opp {
            best_opp = opp_eff;
        }
    }
    if best_opp == i16::MIN {
        best_opp = 0;
    }

    let is_hard = difficulty == AiDifficulty::Hard;
    let is_med = difficulty == AiDifficulty::Medium;

    let mut value = (my_eff as f32) * 14.0 - (best_opp as f32) * 10.5;
    if my_eff >= eff_target - 2 {
        value += 8.0;
    }

    let my_runway_steps = if is_hard {
        lablife_rules::types::STEPS_PER_MOVE
    } else if is_med {
        3
    } else {
        0
    };
    if let Some(ex) = me.explorer {
        let eval_steps = state
            .paused_move
            .filter(|m| m.target_player_id == player_id)
            .map_or(lablife_rules::types::STEPS_PER_MOVE, |m| m.steps_remaining);
        let outlook = evaluate_move_outlook(
            state,
            player_id,
            ex,
            eval_steps,
            true,
            my_runway_steps,
        );
        value += outlook * if is_hard { 5.4 } else { 4.2 };
        if is_hard || is_med {
            let imm_runway = measure_safe_runway(state, ex, eval_steps);
            if imm_runway < 2 {
                value -= if is_hard { 8.5 } else { 4.5 };
            }
        }
    }

    let mut weighted_threat = 0.0f32;
    let mut total_weight = 0.0f32;
    for p in &state.players {
        if lablife_rules::engine::is_teammate(state, p.id, player_id) {
            continue;
        }
        let Some(ex) = p.explorer else { continue };
        let w = opponent_threat_weight(state, p, my_eff);
        let opp_outlook = evaluate_move_outlook(
            state,
            p.id,
            ex,
            lablife_rules::types::STEPS_PER_MOVE,
            true,
            if is_hard { 2 } else { 0 },
        );
        weighted_threat += opp_outlook * w;
        total_weight += w;

        let opp_eff = lablife_rules::engine::effective_team_score(state, p.id);
        let opp_imminent = if state.is_twin_explorers
            && state.ruleset.two_player_mode == lablife_rules::types::TwoPlayerMode::TwinExplorersMin
        {
            let partner_done = lablife_rules::engine::partner_seat(state, p.id)
                .is_some_and(|pid| state.players[pid as usize].score >= eff_target);
            partner_done && (p.score as f32) + opp_outlook >= (eff_target as f32) - 0.5
        } else {
            (opp_eff as f32) + opp_outlook >= (eff_target as f32) - 0.5
        };
        if (is_hard || is_med) && opp_imminent {
            value -= if is_hard { 68.0 } else { 34.0 };
        }
    }

    if (is_hard || is_med) && total_weight > 0.0 {
        let scale = if is_hard { 4.4 } else { 2.1 };
        value -= (weighted_threat / total_weight) * scale;
    }

    value += (count_board_goal_matches(state, me) as f32) * 1.0;

    // Cap hand evaluation to top-3 cards so TrimHand / Draw2Keep3 / Draw3Keep3 / Greed
    // never double-count temporary 4-5 card hands, and score cards without hardcoded power bias!
    let mut card_vals: Vec<f32> = me
        .hand
        .iter()
        .map(|&cid| {
            let mut cv = 0.45f32;
            if shares_power_with_goal(state, me, cid) {
                cv += 0.55;
            }
            cv
        })
        .collect();
    if card_vals.len() > 3 {
        card_vals.sort_by(|a, b| b.total_cmp(a));
        card_vals.truncate(3);
    }
    value += card_vals.iter().sum::<f32>();

    value
}

/// Index-returning variant of `prune_candidate_actions` (avoids cloning `actions` when
/// `get_candidate_actions` scores non-placement phases). Bit-identical RNG & sort order.
pub fn prune_candidate_indices(
    state: &GameState,
    actions: &[GameAction],
    limit: usize,
    rng_state: &mut u32,
    actor_id: PlayerId,
) -> Vec<usize> {
    if actions.len() <= limit {
        return (0..actions.len()).collect();
    }

    let my_coord = state.players[actor_id as usize]
        .explorer
        .map(|e| e.pos.coord);

    let mut leader_coord: Option<HexCoord> = None;
    let mut best_opp = i16::MIN;
    for p in &state.players {
        if lablife_rules::engine::is_teammate(state, p.id, actor_id) {
            continue;
        }
        if let Some(ex) = p.explorer
            && p.score > best_opp {
                best_opp = p.score;
                leader_coord = Some(ex.pos.coord);
            }
    }

    let mut anchors = [HexCoord::ORIGIN; 6];
    let mut n_anchors = 0usize;
    if let Some(c) = my_coord {
        anchors[n_anchors] = c;
        n_anchors += 1;
    }
    if let Some(c) = leader_coord
        && !anchors[..n_anchors].contains(&c) {
            anchors[n_anchors] = c;
            n_anchors += 1;
        }
    for p in &state.players {
        if let Some(ex) = p.explorer
            && n_anchors < 6 && !anchors[..n_anchors].contains(&ex.pos.coord) {
                anchors[n_anchors] = ex.pos.coord;
                n_anchors += 1;
            }
    }
    let anchor_slice = &anchors[..n_anchors];

    let min_dist = |coord: HexCoord| -> f32 {
        if anchor_slice.is_empty() {
            return 5.0;
        }
        let mut best = f32::INFINITY;
        for (i, &a) in anchor_slice.iter().enumerate() {
            let d = (hex_distance(coord, a) as f32) + if i >= 2 { 0.6 } else { 0.0 };
            if d < best {
                best = d;
            }
        }
        best
    };

    let mut scored: Vec<(usize, f32)> = actions
        .iter()
        .enumerate()
        .map(|(idx, &a)| {
            let (ns, r) = next_rng(*rng_state);
            *rng_state = ns;
            let mut priority = (r as f32) * 0.45;
            match a {
                GameAction::PlayCard { coord, .. } | GameAction::SetupPlace { coord, .. } => {
                    priority += 10.0 - min_dist(coord) * 2.2;
                }
                GameAction::PowerBrawn { from, to, .. } => {
                    priority += 10.0 - min_dist(from) * 1.4 - min_dist(to) * 1.6;
                }
                GameAction::PowerDeviance { coord_a, coord_b, .. } => {
                    priority += 10.0 - min_dist(coord_a) - min_dist(coord_b);
                }
                GameAction::PowerCreativity { target, .. } => {
                    priority += 10.0 - min_dist(target) * 2.0;
                }
                GameAction::PowerCreativityMarket { .. } => {
                    priority += 9.5;
                }
                GameAction::PowerLogic { coord, .. } | GameAction::PowerKnowHow { coord } => {
                    priority += 10.0 - min_dist(coord) * 2.0;
                }
                GameAction::GreedReinventGoal { .. } | GameAction::DraftMarketCard { .. } => {
                    priority += 10.5;
                }
                GameAction::SetupGoal { .. }
                | GameAction::SetupExplorer { .. }
                | GameAction::ChooseTurnOrder { .. }
                | GameAction::UseAvatarAbility
                | GameAction::StepMove { .. }
                | GameAction::ChooseVoidGoal { .. }
                | GameAction::SelectSwappedGoal { .. }
                | GameAction::ChoosePower { .. }
                | GameAction::DeclinePower
                | GameAction::PowerFizzle
                | GameAction::PowerCuriosity { .. }
                | GameAction::PowerCharm { .. }
                | GameAction::PowerGusto
                | GameAction::PowerCommand { .. }
                | GameAction::PowerStealth { .. }
                | GameAction::PowerSanctuary { .. }
                | GameAction::PowerLuck
                | GameAction::PowerPhilosophy { .. }
                | GameAction::PowerFaith { .. }
                | GameAction::PowerWit { .. }
                | GameAction::PowerGreed
                | GameAction::PowerLust { .. }
                | GameAction::DiscardHandCard { .. }
                | GameAction::ChooseExhaustion { .. }
                | GameAction::PauseMoveToPlay => {}
            }
            (idx, priority)
        })
        .collect();

    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored.truncate(limit);
    scored.into_iter().map(|(idx, _)| idx).collect()
}

pub fn prune_candidate_actions(
    state: &GameState,
    actions: Vec<GameAction>,
    limit: usize,
    rng_state: &mut u32,
    actor_id: PlayerId,
) -> Vec<GameAction> {
    if actions.len() <= limit {
        return actions;
    }
    let indices = prune_candidate_indices(state, &actions, limit, rng_state, actor_id);
    indices.into_iter().map(|i| actions[i]).collect()
}

use crate::heuristic_market::pick_best_by_score;

fn evaluate_state_after_resolution(
    state: &GameState,
    actor_id: PlayerId,
    difficulty: AiDifficulty,
) -> f32 {
    match &state.phase {
        GamePhase::Move(mv) => {
            let target = &state.players[mv.target_player_id as usize];
            let scorer_id = lablife_rules::engine::move_scorer_id(state, *mv);
            let is_hijack = scorer_id != mv.target_player_id;
            let maximize = mv.controller_player_id == scorer_id;
            let base = evaluate_state_for_player(state, actor_id, difficulty);
            let Some(ex) = target.explorer else {
                return base;
            };
            let runway = if difficulty == AiDifficulty::Hard {
                lablife_rules::types::STEPS_PER_MOVE
            } else {
                3
            };
            let outlook = if is_hijack {
                evaluate_hijack_command_outlook(state, scorer_id, ex, mv.steps_remaining)
            } else {
                evaluate_move_outlook(
                    state,
                    mv.target_player_id,
                    ex,
                    mv.steps_remaining,
                    maximize,
                    runway,
                )
            };
            if scorer_id == actor_id {
                base + outlook * 10.0
            } else {
                let my_score = state.players[actor_id as usize].score;
                let threat = opponent_threat_weight(state, &state.players[scorer_id as usize], my_score);
                base - outlook * (7.0 + threat * 2.5)
            }
        }
        GamePhase::ResolvePower { .. } => {
            evaluate_state_for_player(state, actor_id, difficulty) + 1.5
        }
        GamePhase::SetupGoal { .. }
        | GamePhase::SetupPlace { .. }
        | GamePhase::SetupExplorer { .. }
        | GamePhase::ChooseTurnOrder
        | GamePhase::ChooseVoidGoal { .. }
        | GamePhase::SelectSwappedGoal { .. }
        | GamePhase::PlayCard { .. }
        | GamePhase::ChoosePower { .. }
        | GamePhase::DraftMarket { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => evaluate_state_for_player(state, actor_id, difficulty),
    }
}

pub fn choose_ai_action(
    raw_state: &GameState,
    difficulty: AiDifficulty,
    rng_state: &mut u32,
) -> GameAction {
    let actions = get_legal_actions(raw_state, 250);
    assert!(
        !actions.is_empty(),
        "No legal actions in {:?}",
        raw_state.phase
    );
    if actions.len() == 1 {
        return actions[0];
    }

    let actor_id = get_acting_player_index(raw_state).unwrap_or(raw_state.active_player_index);

    // Scrub hidden draw_pile order (fair determinization) so Heuristic AI can never peek
    // at top-of-deck cards during Move-into-Void, Luck, Greed, or PlayCard lookahead!
    let mut scrubbed = raw_state.clone();
    if scrubbed.draw_pile.len() > 1 {
        let mut s = *rng_state;
        for i in (1..scrubbed.draw_pile.len()).rev() {
            let (ns, r) = next_rng(s);
            s = ns;
            let j = ((r * ((i + 1) as f64)).floor() as usize).min(i);
            scrubbed.draw_pile.swap(i, j);
        }
        *rng_state = s;
    }
    let state = &scrubbed;

    if difficulty == AiDifficulty::Easy {
        let (ns, r) = next_rng(*rng_state);
        *rng_state = ns;
        if r < 0.45 {
            let (ns2, r2) = next_rng(*rng_state);
            *rng_state = ns2;
            let idx = ((r2 * actions.len() as f64).floor() as usize).min(actions.len() - 1);
            return actions[idx];
        }
        let sample = prune_candidate_actions(state, actions, 24, rng_state, actor_id);
        return pick_best_by_score(
            &sample,
            |a| {
                apply_action(state, a)
                    .map_or(-1e9, |next| evaluate_state_for_player(&next, actor_id, AiDifficulty::Easy))
            },
            rng_state,
            6.0,
        );
    }

    match &state.phase {
        GamePhase::Move(mv) => {
            let scorer_id = lablife_rules::engine::move_scorer_id(state, *mv);
            let is_hijack = scorer_id != mv.target_player_id;
            let maximize = mv.controller_player_id == scorer_id;
            let runway = if difficulty == AiDifficulty::Hard {
                lablife_rules::types::STEPS_PER_MOVE
            } else {
                3
            };
            let target_id = mv.target_player_id;
            let prev_score = state.players[scorer_id as usize].score;
            let temp = if difficulty == AiDifficulty::Medium {
                0.4
            } else {
                0.0
            };
            pick_best_by_score(
                &actions,
                |a| {
                    let Ok(next) = apply_action(state, a) else {
                        return -1e9;
                    };
                    if let GamePhase::GameOver { winner_ids, .. } = &next.phase {
                        return if winner_ids.contains(&actor_id) {
                            10_000.0
                        } else {
                            -10_000.0
                        };
                    }
                    let scorer = &next.players[scorer_id as usize];
                    let score_gain = ((scorer.score - prev_score) as f32) * 13.0;
                    if matches!(a, GameAction::PauseMoveToPlay)
                        && let Some(pmv) = next.paused_move
                    {
                        // Evaluate mid-stride play strictly over PlayCard placements and require
                        // strict stride improvement over continuing without pausing!
                        let base_out = state.players[target_id as usize].explorer.map_or(
                            0.0,
                            |ex| {
                                evaluate_move_outlook(
                                    state,
                                    target_id,
                                    ex,
                                    pmv.steps_remaining,
                                    true,
                                    runway,
                                ) * 12.0
                            },
                        );
                        let play_acts = get_legal_actions(&next, 32);
                        let mut best_pause = f32::NEG_INFINITY;
                        for pa in play_acts {
                            if !matches!(pa, GameAction::PlayCard { .. }) {
                                continue;
                            }
                            if let Ok(after_play) = apply_action(&next, pa) {
                                let out = after_play.players[target_id as usize].explorer.map_or(
                                    0.0,
                                    |ex| {
                                        evaluate_move_outlook(
                                            &after_play,
                                            target_id,
                                            ex,
                                            pmv.steps_remaining,
                                            true,
                                            runway,
                                        ) * 12.0
                                    },
                                );
                                if out > best_pause {
                                    best_pause = out;
                                }
                            }
                        }
                        if best_pause > f32::NEG_INFINITY {
                            return if pmv.steps_remaining > 0 && best_pause <= base_out + 0.5 {
                                best_pause - 1.5
                            } else {
                                best_pause
                            };
                        }
                    }
                    let rem = if let GamePhase::Move(m2) = &next.phase {
                        m2.steps_remaining
                    } else {
                        0
                    };
                    let outlook = next.players[target_id as usize]
                        .explorer
                        .map_or(0.0, |ex| {
                            if is_hijack {
                                evaluate_hijack_command_outlook(&next, scorer_id, ex, rem) * 12.0
                            } else {
                                evaluate_move_outlook(&next, target_id, ex, rem, maximize, runway)
                                    * 12.0
                            }
                        });
                    let total = score_gain + outlook;
                    if maximize { total } else { -total }
                },
                rng_state,
                temp,
            )
        }
        GamePhase::ChooseVoidGoal { player_id, .. } => {
            // Use ONLY public board matches (+ public Crossroads cards under Crossroads3); never peek at hidden draw_pile!
            let p = &state.players[*player_id as usize];
            let current_matches = count_board_goal_matches(state, p) as f32;
            let want_swap = if state.ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
                && !state.crossroads_cards.is_empty()
            {
                let best_cr = state
                    .crossroads_cards
                    .iter()
                    .map(|&cid| count_board_matches_for_card(state, cid))
                    .max()
                    .unwrap_or(0) as f32;
                best_cr > current_matches
            } else if state.ruleset.goal_swap_mode == GoalSwapMode::Draw2Pick1 {
                let expected_best2 = 0.312 * (state.board.len() as f32);
                current_matches + 0.35 < expected_best2
            } else {
                let expected_random = 0.2353 * (state.board.len() as f32);
                current_matches + 0.5 < expected_random
            };
            if want_swap
                && actions.contains(&GameAction::ChooseVoidGoal { swap_goal: true })
            {
                GameAction::ChooseVoidGoal { swap_goal: true }
            } else {
                GameAction::ChooseVoidGoal { swap_goal: false }
            }
        }
        GamePhase::SetupGoal { .. } => {
            let player = &state.players[actor_id as usize];
            let temp = if difficulty == AiDifficulty::Medium {
                0.5
            } else {
                0.0
            };
            pick_best_by_score(
                &actions,
                |a| {
                    let GameAction::SetupGoal { card_id } = a else {
                        return 0.0;
                    };
                    let goal = state.card(card_id);
                    let mut syn = 0.0;
                    for &other_id in &player.hand {
                        if other_id == card_id {
                            continue;
                        }
                        if (state.card(other_id).power_mask() & goal.power_mask()) != 0 {
                            syn += 3.0;
                        }
                    }
                    syn
                },
                rng_state,
                temp,
            )
        }
        GamePhase::SetupExplorer { .. } => {
            let cap = if difficulty == AiDifficulty::Hard { 80 } else { 40 };
            let sample = prune_candidate_actions(state, actions, cap, rng_state, actor_id);
            let runway = if difficulty == AiDifficulty::Hard {
                lablife_rules::types::STEPS_PER_MOVE
            } else {
                3
            };
            let temp = if difficulty == AiDifficulty::Medium {
                0.35
            } else {
                0.0
            };
            pick_best_by_score(
                &sample,
                |a| {
                    let GameAction::SetupExplorer { pos, facing } = a else {
                        return 0.0;
                    };
                    evaluate_move_outlook(
                        state,
                        actor_id,
                        ExplorerState { pos, facing },
                        lablife_rules::types::STEPS_PER_MOVE,
                        true,
                        runway,
                    )
                },
                rng_state,
                temp,
            )
        }
        GamePhase::ChoosePower { .. } => {
            let follow_cap = if difficulty == AiDifficulty::Hard { 32 } else { 16 };
            let temp = if difficulty == AiDifficulty::Medium {
                0.4
            } else {
                0.0
            };
            let mut local_rng = *rng_state;
            let best = pick_best_by_score(
                &actions,
                |a| {
                    let Ok(next) = apply_action(state, a) else {
                        return -1e9;
                    };
                    let next_acts = prune_candidate_actions(
                        &next,
                        get_legal_actions(&next, 140),
                        follow_cap,
                        &mut local_rng,
                        actor_id,
                    );
                    let mut best_follow = f32::NEG_INFINITY;
                    for follow in next_acts {
                        if let Ok(r2) = apply_action(&next, follow) {
                            let v = evaluate_state_after_resolution(&r2, actor_id, difficulty);
                            if v > best_follow {
                                best_follow = v;
                            }
                        }
                    }
                    best_follow
                },
                rng_state,
                temp,
            );
            *rng_state = local_rng;
            best
        }
        GamePhase::DraftMarket { .. } => {
            let temp = if difficulty == AiDifficulty::Medium { 0.4 } else { 0.0 };
            pick_best_by_score(
                &actions,
                |a| crate::heuristic_market::score_draft_market_action(state, actor_id, a),
                rng_state,
                temp,
            )
        }
        GamePhase::SetupPlace { .. }
        | GamePhase::ChooseTurnOrder
        | GamePhase::SelectSwappedGoal { .. }
        | GamePhase::PlayCard { .. }
        | GamePhase::ResolvePower { .. }
        | GamePhase::TrimHand { .. }
        | GamePhase::DrawExhausted { .. }
        | GamePhase::GameOver { .. } => {
            let cap = if difficulty == AiDifficulty::Hard { 46 } else { 22 };
            let candidates = prune_candidate_actions(state, actions, cap, rng_state, actor_id);

            if difficulty == AiDifficulty::Hard && matches!(state.phase, GamePhase::PlayCard { .. })
            {
                let mut by_card: HashMap<lablife_core::CardId, Vec<(GameAction, GameState, f32)>> =
                    HashMap::new();
                for &action in &candidates {
                    if let GameAction::PlayCard { card_id, .. } = action
                        && let Ok(next) = apply_action(state, action) {
                            let pre = evaluate_state_for_player(&next, actor_id, AiDifficulty::Hard);
                            by_card.entry(card_id).or_default().push((action, next, pre));
                        }
                }

                let mut beam: Vec<(GameAction, GameState)> = Vec::new();
                for &action in &candidates {
                    if let GameAction::GreedReinventGoal { .. } = action
                        && let Ok(next) = apply_action(state, action)
                    {
                        beam.push((action, next));
                    }
                }
                for list in by_card.values_mut() {
                    list.sort_by(|a, b| b.2.total_cmp(&a.2));
                    for (action, next, _) in list.drain(..list.len().min(5)) {
                        beam.push((action, next));
                    }
                }

                if !beam.is_empty() {
                    let mut best_score = f32::NEG_INFINITY;
                    let mut best_actions: Vec<GameAction> = Vec::new();
                    for (action, next) in beam {
                        let mut score =
                            evaluate_state_after_resolution(&next, actor_id, AiDifficulty::Hard);
                        if matches!(next.phase, GamePhase::ChoosePower { .. }) {
                            let power_choices = get_legal_actions(&next, 4);
                            let mut best_pv = f32::NEG_INFINITY;
                            for pc in power_choices {
                                if let Ok(r_power) = apply_action(&next, pc) {
                                    let res_acts = prune_candidate_actions(
                                        &r_power,
                                        get_legal_actions(&r_power, 60),
                                        10,
                                        rng_state,
                                        actor_id,
                                    );
                                    for ra in res_acts {
                                        if let Ok(r_done) = apply_action(&r_power, ra) {
                                            let v = evaluate_state_after_resolution(
                                                &r_done,
                                                actor_id,
                                                AiDifficulty::Hard,
                                            );
                                            if v > best_pv {
                                                best_pv = v;
                                            }
                                        }
                                    }
                                }
                            }
                            if best_pv > f32::NEG_INFINITY {
                                score = best_pv;
                            }
                        }

                        if score > best_score + 1e-6 {
                            best_score = score;
                            best_actions.clear();
                            best_actions.push(action);
                        } else if (score - best_score).abs() <= 1e-6 {
                            best_actions.push(action);
                        }
                    }

                    let (ns, r) = next_rng(*rng_state);
                    *rng_state = ns;
                    let idx =
                        ((r * best_actions.len() as f64).floor() as usize).min(best_actions.len() - 1);
                    return best_actions[idx];
                }
            }

            let temp = if difficulty == AiDifficulty::Medium {
                0.45
            } else {
                0.0
            };
            pick_best_by_score(
                &candidates,
                |a| {
                    apply_action(state, a)
                        .map_or(-1e9, |next| evaluate_state_after_resolution(&next, actor_id, difficulty))
                },
                rng_state,
                temp,
            )
        }
    }
}
