#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod board;
pub mod cards;
pub mod config;
pub mod engine;
pub mod error;
pub mod invariants;
pub mod modes;
#[cfg(test)]
mod proptest_invariants;
pub mod session;
pub mod types;

pub use board::{
    CoordSet8, card_exit_mask, compute_card_reachability, is_on_sightline,
    is_on_sightline_with_overlay, sightline_ray, sightline_ray_with_overlay,
    trace_sightline_coords,
};
pub use cards::determinize_hidden_cards;
pub use config::{
    BoardGeometry, CharmCommandTreatment, ClockCoupling, CommonSoloAxes, DefenseSlot, DualCadence,
    ErosionRule, HunterMotion, PatronMotion, PatronScoring, RivalBoardMode, RivalMotion,
    RivalSanctuaryMode, RulesetToSoloAdapter, SoloArchetypeConfig, SoloConfig, SoloLuckMode,
    SoloPlaymatRimMode, SoloRulebookDelta, SoloRulebookProjection, SoloTurnOrderMode,
    StalkerBountyMode, StrikeSeverity,
};
pub use engine::{
    apply_action, apply_action_mut, create_solo_game, get_all_legal_actions, get_legal_actions,
    is_power_live,
};
pub use error::SoloError;
pub use invariants::assert_solo_invariants;
pub use modes::{SoloMode, SoloModeHooks, shadow_hunt_end_of_turn_danger_coords};
pub use session::{
    SoloEvent, SoloReplay, SoloSession, SoloTurnDelta, solo_target_points, synthesize_solo_events,
};
pub use types::{
    AfterSoloMove, ArchetypeState, MoveKind, SoloAction, SoloActor, SoloDefeatReason, SoloOutcome,
    SoloPhase, SoloState, SoloTelemetry, SplitMix64,
};
