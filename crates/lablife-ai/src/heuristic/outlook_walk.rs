use super::eval::count_board_goal_matches;
use super::outlook::{OutlookCtx, OutlookMemo, measure_safe_runway_inner};
use lablife_rules::engine::shares_power_with_goal;
use lablife_rules::graph::{HexFootprint, StepOutcome, step_explorer_with_overlay2_known};
use lablife_rules::types::{ExplorerState, GameState, HexCoord, VoidBehavior};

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

pub(super) struct OutlookWalk<'a, 'b> {
    pub(super) state: &'a GameState,
    pub(super) ctx: &'a OutlookCtx,
    pub(super) footprint: Option<&'b mut HexFootprint>,
    pub(super) memo: Option<&'b mut OutlookMemo>,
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

    pub(super) fn step(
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
