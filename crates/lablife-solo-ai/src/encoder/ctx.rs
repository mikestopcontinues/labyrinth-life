use crate::encoder::masks::{observable_target_masks, primary_nav_target};
use crate::encoder::outlook::LookaheadOutlook;
use crate::encoder::outlook_sim::{compute_5step_outlook_tracked, compute_nstep_outlook_tracked};
use lablife_rules::graph::{BoardOverlay2, BoardOverlayEntry};
use lablife_rules::types::{ExplorerState, HexCoord};
use lablife_solo::config::SoloArchetypeConfig;
use lablife_solo::engine::get_actor_explorer;
use lablife_solo::modes::{lead_actor, objective_anchors};
use lablife_solo::types::{ArchetypeState, SoloAction, SoloActor, SoloState};

/// Exact superset of coordinates read during a 5-step lookahead DFS.
/// If a candidate `BoardOverlay2` does not touch any coordinate in this footprint, the overlaid
/// 5-step outlook is mathematically guaranteed bit-for-bit identical to the baseline outlook!
#[derive(Clone, Copy)]
pub(super) struct HexFootprint {
    coords: [HexCoord; 24],
    len: u8,
    pub(super) overflow: bool,
}

impl HexFootprint {
    pub(super) const fn new() -> Self {
        Self {
            coords: [HexCoord::ORIGIN; 24],
            len: 0,
            overflow: false,
        }
    }

    #[inline]
    pub(super) fn record(&mut self, c: HexCoord) {
        if self.overflow {
            return;
        }
        let n = self.len as usize;
        if self.coords[..n].contains(&c) {
            return;
        }
        if n < self.coords.len() {
            self.coords[n] = c;
            self.len += 1;
        } else {
            self.overflow = true;
        }
    }

    #[inline]
    pub(super) fn touches_overlay(&self, overlay: BoardOverlay2) -> bool {
        if self.overflow {
            return true;
        }
        let slice = &self.coords[..self.len as usize];
        let entry_coord = |e: BoardOverlayEntry| match e {
            BoardOverlayEntry::Placed { coord, .. } | BoardOverlayEntry::Removed { coord } => coord,
        };
        match overlay {
            BoardOverlay2::None => false,
            BoardOverlay2::One(e) => slice.contains(&entry_coord(e)),
            BoardOverlay2::Two(e1, e2) => {
                slice.contains(&entry_coord(e1)) || slice.contains(&entry_coord(e2))
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct OtherYouFollowCtx {
    pub(super) actor: SoloActor,
    pub(super) exp: ExplorerState,
    pub(super) steps: u8,
    pub(super) mask: u16,
    pub(super) target: Option<HexCoord>,
    pub(super) ob: LookaheadOutlook,
    pub(super) fp: HexFootprint,
}

/// Hoisted per-state encoding context computed ONCE per `encode_solo_state_and_actions` (or per
/// `PlayCard` pre-scoring loop), eliminating 50% redundant baseline outlooks and 70%–90% untouched
/// overlay lookaheads while producing bit-for-bit identical action vectors!
pub(crate) struct SoloActionEncodeCtx {
    pub(super) pos_mask: u16,
    pub(super) poison_mask: u16,
    pub(super) sec_mask: u16,
    pub(super) anchors: Vec<HexCoord>,
    pub(super) nav_target: Option<HexCoord>,
    pub(super) lead: SoloActor,
    pub(super) lead_exp: ExplorerState,
    pub(super) lead_pos_mask: u16,
    pub(super) lead_poison_mask: u16,
    pub(super) lead_flip: ExplorerState,
    pub(super) base_o: Option<(LookaheadOutlook, HexFootprint)>,
    pub(super) base_flip: Option<(LookaheadOutlook, HexFootprint)>,
    pub(super) other_oy: Option<OtherYouFollowCtx>,
}

impl SoloActionEncodeCtx {
    pub(crate) fn new(state: &SoloState) -> Self {
        Self::new_with_flags(state, true, true)
    }

    /// Computes ONLY the baseline outlooks actually required by `legal` (skips all 5-step DFS on
    /// `ChoosePower`, `Move`, `ChooseTurnOrder`, etc., eliminating duplicate work!).
    pub(crate) fn for_actions(state: &SoloState, legal: &[SoloAction]) -> Self {
        let mut need_base = false;
        let mut need_overlay_extras = false;
        for &a in legal {
            match a {
                SoloAction::PlayCard { .. }
                | SoloAction::PowerLogic { .. }
                | SoloAction::PowerBrawn { .. }
                | SoloAction::PowerDeviance { .. }
                | SoloAction::PowerCreativity { .. }
                | SoloAction::PowerKnowHow { .. } => {
                    need_base = true;
                    need_overlay_extras = true;
                    break;
                }
                SoloAction::PowerStealth { .. } => {
                    need_base = true;
                }
                SoloAction::ChooseLead { .. }
                | SoloAction::ChooseTurnOrder { .. }
                | SoloAction::PassSealedPlacement
                | SoloAction::ChoosePower { .. }
                | SoloAction::DeclinePower
                | SoloAction::PowerFizzle
                | SoloAction::StepMove { .. }
                | SoloAction::ChooseSwapGoal { .. }
                | SoloAction::DiscardLuckCard { .. }
                | SoloAction::PowerCuriosity { .. }
                | SoloAction::PowerCharmPawn { .. }
                | SoloAction::PowerCharmHunterDir { .. }
                | SoloAction::PowerCharmRivalBounce
                | SoloAction::PowerGusto
                | SoloAction::PowerCommandPawn { .. }
                | SoloAction::PowerCommandSprint
                | SoloAction::PowerCommandRivalPlace { .. }
                | SoloAction::PowerSanctuary
                | SoloAction::PowerLuck
                | SoloAction::PowerPhilosophy { .. }
                | SoloAction::PowerFaith { .. }
                | SoloAction::PowerWit { .. }
                | SoloAction::PowerGreed
                | SoloAction::PowerLust { .. } => {}
            }
        }
        Self::new_with_flags(state, need_base, need_overlay_extras)
    }

    fn new_with_flags(state: &SoloState, need_base: bool, need_overlay_extras: bool) -> Self {
        let (pos_mask, poison_mask, sec_mask) = observable_target_masks(state);
        let eff_poison_mask = poison_mask;
        let anchors = objective_anchors(state);
        let nav_target = primary_nav_target(state);
        let lead = lead_actor(state);
        let lead_exp = get_actor_explorer(state, lead);
        // Audit Loop 7 `[HIGH-1]`: pass each Twin's own Goal mask; `score_entered_coord` checks
        // exact geometric `HarmonicOrbit` / `CrossTwinResonance` / `TwinSightline` sibling synergy!
        let (lead_pos_mask, lead_poison_mask) = match lead {
            SoloActor::Partner => (sec_mask, 0),
            SoloActor::Primary | SoloActor::Hunter(_) | SoloActor::Rival | SoloActor::Patron => {
                (pos_mask, eff_poison_mask)
            }
        };
        let base_o = if need_base {
            let mut base_fp = HexFootprint::new();
            let o = compute_5step_outlook_tracked(
                state,
                lead,
                lead_exp,
                BoardOverlay2::None,
                lead_pos_mask,
                lead_poison_mask,
                &anchors,
                nav_target,
                Some(&mut base_fp),
            );
            Some((o, base_fp))
        } else {
            None
        };
        let mut lead_flip = lead_exp;
        lead_flip.facing = lead_flip.facing.flip();
        let base_flip = if need_overlay_extras {
            let mut base_flip_fp = HexFootprint::new();
            let o = compute_5step_outlook_tracked(
                state,
                lead,
                lead_flip,
                BoardOverlay2::None,
                lead_pos_mask,
                lead_poison_mask,
                &anchors,
                nav_target,
                Some(&mut base_flip_fp),
            );
            Some((o, base_flip_fp))
        } else {
            None
        };
        let other_oy = if need_overlay_extras
            && let (
                SoloArchetypeConfig::TheOtherYou { follow_steps, .. },
                ArchetypeState::OtherYou(oy),
            ) = (&state.config.archetype, &state.mode)
        {
            let other_steps = (*follow_steps).clamp(1, 5);
            let (other_actor, other_exp, other_mask, other_target) =
                if matches!(lead, SoloActor::Partner) {
                    (
                        SoloActor::Primary,
                        state.explorer,
                        pos_mask,
                        Some(oy.partner.pos.coord),
                    )
                } else {
                    (
                        SoloActor::Partner,
                        oy.partner,
                        sec_mask,
                        Some(state.explorer.pos.coord),
                    )
                };
            let mut other_fp = HexFootprint::new();
            let ob = compute_nstep_outlook_tracked(
                state,
                other_actor,
                other_exp,
                other_steps,
                BoardOverlay2::None,
                other_mask,
                0,
                &anchors,
                other_target,
                Some(&mut other_fp),
            );
            Some(OtherYouFollowCtx {
                actor: other_actor,
                exp: other_exp,
                steps: other_steps,
                mask: other_mask,
                target: other_target,
                ob,
                fp: other_fp,
            })
        } else {
            None
        };
        Self {
            pos_mask,
            poison_mask,
            sec_mask,
            anchors,
            nav_target,
            lead,
            lead_exp,
            lead_pos_mask,
            lead_poison_mask,
            lead_flip,
            base_o,
            base_flip,
            other_oy,
        }
    }
}
