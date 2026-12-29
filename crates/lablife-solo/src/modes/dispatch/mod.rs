mod other_you;
mod patron_tour;
mod shadow_hunt;
mod usurpers_wake;

pub use other_you::TheOtherYouMode;
pub use patron_tour::PatronTourMode;
pub use shadow_hunt::ShadowHuntMode;
pub use usurpers_wake::UsurpersWakeMode;

use crate::board::CoordSet8;
use crate::config::{CharmCommandTreatment, ClockCoupling, SoloArchetypeConfig, SoloConfig};
use crate::error::SoloError;
use crate::types::{
    AfterSoloMove, ArchetypeState, SoloAction, SoloActor, SoloDefeatReason, SoloOutcome, SoloPhase,
    SoloState,
};
use lablife_rules::types::{
    BoardMap, CardDef, CardId, EdgeIdx, ExplorerState, HexCoord, PlaymatSpec,
};

/// Closed 4-mode discriminator matching the crowned solo archetypes and their preserved encoder slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoloMode {
    TheOtherYou,
    ShadowHunt,
    UsurpersWake,
    PatronTour,
}

impl SoloMode {
    #[inline]
    #[must_use]
    pub const fn from_config(cfg: &SoloArchetypeConfig) -> Self {
        match cfg {
            SoloArchetypeConfig::TheOtherYou { .. } => Self::TheOtherYou,
            SoloArchetypeConfig::ShadowHunt { .. } => Self::ShadowHunt,
            SoloArchetypeConfig::UsurpersWake { .. } => Self::UsurpersWake,
            SoloArchetypeConfig::PatronTour { .. } => Self::PatronTour,
        }
    }

    #[inline]
    #[must_use]
    pub const fn from_state(mode: &ArchetypeState) -> Self {
        match mode {
            ArchetypeState::OtherYou(_) => Self::TheOtherYou,
            ArchetypeState::ShadowHunt(_) => Self::ShadowHunt,
            ArchetypeState::UsurpersWake(_) => Self::UsurpersWake,
            ArchetypeState::PatronTour(_) => Self::PatronTour,
        }
    }

    #[inline]
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::TheOtherYou => "the-other-you",
            Self::ShadowHunt => "shadow-hunt",
            Self::UsurpersWake => "usurpers-wake",
            Self::PatronTour => "patron-tour",
        }
    }

    /// Preserved `solo-v7b` `RULE_DIM` one-hot encoder slot (`{0, 1, 4, 7}`).
    #[inline]
    #[must_use]
    pub const fn arch_idx(self) -> u8 {
        match self {
            Self::TheOtherYou => 0,
            Self::ShadowHunt => 1,
            Self::UsurpersWake => 4,
            Self::PatronTour => 7,
        }
    }
}

/// Static-dispatch lifecycle hooks implemented by each of the 4 crowned solo mode adapters.
/// Dispatched exclusively through the single closed `dispatch_solo_mode!` match (zero `dyn`).
pub trait SoloModeHooks {
    const MODE: SoloMode;

    fn setup(
        config: &SoloConfig,
        board: &BoardMap,
        cards: &[CardDef],
        playmat: Option<PlaymatSpec>,
        pool: &mut Vec<CardId>,
        default_explorer: ExplorerState,
        initial_phase: &mut SoloPhase,
    ) -> Result<(ExplorerState, ArchetypeState), SoloError>;

    fn deal_reserve_persona(
        config: &SoloConfig,
        cards: &[CardDef],
        mode: &mut ArchetypeState,
        unseen_reserve: &mut Vec<CardId>,
    );

    fn active_goal_power_mask(state: &SoloState) -> u16;
    fn objective_anchors(state: &SoloState, anchors: &mut Vec<HexCoord>);
    fn has_swappable_goal(state: &SoloState, actor: SoloActor) -> bool;
    fn replace_active_goal(state: &mut SoloState, actor: SoloActor, new_card_id: CardId);
    fn lead_actor(state: &SoloState) -> SoloActor;
    fn non_lead_actor(state: &SoloState) -> SoloActor;
    fn on_hex_entered(
        state: &mut SoloState,
        actor: SoloActor,
        coord: HexCoord,
        card_mask: u16,
    ) -> bool;
    fn on_hazard_hit(state: &mut SoloState) -> bool;
    fn on_restless_violation(state: &mut SoloState);
    fn end_of_turn(state: &mut SoloState) -> bool;
    fn on_deck_or_clock_empty(state: &SoloState, is_separate_clock: bool) -> SoloOutcome;
    fn push_charm_actions(state: &SoloState, out: &mut Vec<SoloAction>, verbatim_only: bool);
    fn push_command_actions(state: &SoloState, out: &mut Vec<SoloAction>, verbatim_only: bool);
    fn push_philosophy_actions(state: &SoloState, out: &mut Vec<SoloAction>);
    fn on_charm_dir(state: &mut SoloState, hunter_idx: u8, edge: EdgeIdx);
    fn command_pawn_params(state: &mut SoloState, target: SoloActor) -> (u8, bool);
    fn on_sanctuary_activated(state: &mut SoloState);
    fn apply_philosophy_swap(state: &mut SoloState, hand_card_id: CardId, slot: u8);
    fn validate_pawns_after_rollover(state: &mut SoloState, playmat: Option<PlaymatSpec>);
    fn start_turn_phase(state: &SoloState) -> Option<SoloPhase>;
    fn lead_move_cadence(state: &SoloState, after: AfterSoloMove) -> (u8, AfterSoloMove);
    fn append_tier1_placement_anchors(
        state: &SoloState,
        playmat: Option<PlaymatSpec>,
        tier1: &mut CoordSet8,
    );
    fn cumulative_score(state: &SoloState) -> i32;
    fn target_points(config: &SoloConfig) -> u32;
}

#[inline]
pub(super) const fn default_empty_outcome(is_separate_clock: bool) -> SoloOutcome {
    if is_separate_clock {
        SoloOutcome::Defeat(SoloDefeatReason::ClockExpired)
    } else {
        SoloOutcome::Defeat(SoloDefeatReason::DeckExhausted)
    }
}

/// Single closed exhaustive dispatcher routing `SoloMode` statically to `M: SoloModeHooks`.
macro_rules! dispatch_solo_mode {
    ($mode:expr, $M:ident => $body:expr) => {
        match $mode {
            SoloMode::TheOtherYou => {
                type $M = TheOtherYouMode;
                $body
            }
            SoloMode::ShadowHunt => {
                type $M = ShadowHuntMode;
                $body
            }
            SoloMode::UsurpersWake => {
                type $M = UsurpersWakeMode;
                $body
            }
            SoloMode::PatronTour => {
                type $M = PatronTourMode;
                $body
            }
        }
    };
}

pub(in crate::modes) fn setup_mode(
    config: &SoloConfig,
    board: &BoardMap,
    cards: &[CardDef],
    playmat: Option<PlaymatSpec>,
    pool: &mut Vec<CardId>,
    default_explorer: ExplorerState,
    initial_phase: &mut SoloPhase,
) -> Result<(ExplorerState, ArchetypeState), SoloError> {
    dispatch_solo_mode!(SoloMode::from_config(&config.archetype), M => {
        M::setup(config, board, cards, playmat, pool, default_explorer, initial_phase)
    })
}

pub fn deal_reserve_persona(
    config: &SoloConfig,
    cards: &[CardDef],
    mode: &mut ArchetypeState,
    unseen_reserve: &mut Vec<CardId>,
) {
    dispatch_solo_mode!(SoloMode::from_config(&config.archetype), M => {
        M::deal_reserve_persona(config, cards, mode, unseen_reserve);
    });
}

pub fn active_goal_power_mask(state: &SoloState) -> u16 {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::active_goal_power_mask(state))
}

pub fn objective_anchors(state: &SoloState) -> Vec<HexCoord> {
    let mut anchors = Vec::with_capacity(8);
    anchors.push(state.explorer.pos.coord);
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::objective_anchors(state, &mut anchors);
    });
    anchors
}

pub fn has_swappable_goal(state: &SoloState, actor: SoloActor) -> bool {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::has_swappable_goal(state, actor))
}

pub fn replace_active_goal(state: &mut SoloState, actor: SoloActor, new_card_id: CardId) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::replace_active_goal(state, actor, new_card_id);
    });
}

pub fn lead_actor(state: &SoloState) -> SoloActor {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::lead_actor(state))
}

pub fn non_lead_actor(state: &SoloState) -> SoloActor {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::non_lead_actor(state))
}

pub fn on_hex_entered(state: &mut SoloState, actor: SoloActor, coord: HexCoord) -> bool {
    let Some(placed_id) = state.board.get(&coord).map(|p| p.card_id) else {
        return false;
    };
    let card_mask = state.card(placed_id).power_mask();
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::on_hex_entered(state, actor, coord, card_mask)
    })
}

pub fn on_mode_hazard_hit(state: &mut SoloState) -> bool {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::on_hazard_hit(state))
}

pub fn on_mode_restless_violation(state: &mut SoloState) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::on_restless_violation(state));
}

pub fn apply_end_of_turn_archetype(state: &mut SoloState) -> bool {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::end_of_turn(state))
}

pub fn on_deck_or_clock_empty(state: &SoloState, is_separate_clock: bool) -> SoloOutcome {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::on_deck_or_clock_empty(state, is_separate_clock)
    })
}

pub fn check_clock_expiration(state: &mut SoloState) -> bool {
    match state.config.common.clock {
        ClockCoupling::SeparateClock { .. } => {
            if let Some(c) = state.clock_pile.pop() {
                state.discard_pile.push(c);
            }
            if state.clock_pile.is_empty() {
                let outcome = on_deck_or_clock_empty(state, true);
                state.phase = SoloPhase::GameOver { outcome };
                return true;
            }
        }
        ClockCoupling::DeckAsClock { .. } => {}
    }
    false
}

pub fn push_charm_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
    let verbatim_only = match state.config.common.charm_command {
        CharmCommandTreatment::StripDeck91 | CharmCommandTreatment::DeadCharmCommand => return,
        CharmCommandTreatment::CursedSelf => {
            let lead_exp = crate::engine::get_actor_explorer(state, lead_actor(state));
            out.push(SoloAction::PowerCuriosity {
                facing: lead_exp.facing.flip(),
            });
            return;
        }
        CharmCommandTreatment::VerbatimPawn => true,
        CharmCommandTreatment::ModeVerb => false,
    };
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::push_charm_actions(state, out, verbatim_only);
    });
}

pub fn push_command_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
    let verbatim_only = match state.config.common.charm_command {
        CharmCommandTreatment::StripDeck91 | CharmCommandTreatment::DeadCharmCommand => return,
        CharmCommandTreatment::CursedSelf => {
            out.push(SoloAction::PowerCommandSprint);
            return;
        }
        CharmCommandTreatment::VerbatimPawn => true,
        CharmCommandTreatment::ModeVerb => false,
    };
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::push_command_actions(state, out, verbatim_only);
    });
}

pub fn push_philosophy_actions(state: &SoloState, out: &mut Vec<SoloAction>) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::push_philosophy_actions(state, out);
    });
}

pub fn on_charm_dir(state: &mut SoloState, hunter_idx: u8, edge: EdgeIdx) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::on_charm_dir(state, hunter_idx, edge);
    });
}

pub fn command_pawn_params(state: &mut SoloState, target: SoloActor) -> (u8, bool) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::command_pawn_params(state, target)
    })
}

pub fn on_sanctuary_activated(state: &mut SoloState) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::on_sanctuary_activated(state);
    });
}

pub fn apply_philosophy_swap(state: &mut SoloState, hand_card_id: CardId, slot: u8) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::apply_philosophy_swap(state, hand_card_id, slot);
    });
}

pub fn validate_pawns_after_rollover(state: &mut SoloState, playmat: Option<PlaymatSpec>) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::validate_pawns_after_rollover(state, playmat);
    });
}

pub fn start_turn_phase(state: &SoloState) -> Option<SoloPhase> {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::start_turn_phase(state))
}

pub fn lead_move_cadence(state: &SoloState, after: AfterSoloMove) -> (u8, AfterSoloMove) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::lead_move_cadence(state, after)
    })
}

pub fn append_tier1_placement_anchors(
    state: &SoloState,
    playmat: Option<PlaymatSpec>,
    tier1: &mut CoordSet8,
) {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => {
        M::append_tier1_placement_anchors(state, playmat, tier1);
    });
}

#[must_use]
pub fn cumulative_score(state: &SoloState) -> i32 {
    dispatch_solo_mode!(SoloMode::from_state(&state.mode), M => M::cumulative_score(state))
}

#[must_use]
pub fn target_points(config: &SoloConfig) -> u32 {
    dispatch_solo_mode!(SoloMode::from_config(&config.archetype), M => M::target_points(config))
}
