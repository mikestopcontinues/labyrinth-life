#![cfg_attr(not(test), deny(clippy::expect_used, clippy::panic))]

pub mod board;
pub mod cards;
pub mod config;
pub mod engine;
pub mod invariants;
pub mod modes;
#[cfg(test)]
mod proptest_invariants;
pub mod types;

pub use board::{
    card_exit_mask, compute_card_reachability, gate_has_usable_through_route,
    verify_ouroboros_circuit, CoordSet8,
};
pub use cards::determinize_hidden_cards;
pub use config::{
    ArithmeticPhilosophyMode, ArithmeticSubMode, BoardGeometry, CasingBonus,
    CharmCommandTreatment, ClockCoupling, CommonSoloAxes, DefenseSlot, DualCadence, ErosionRule,
    ExtractionZone, FerryValidation, GateRing, HeistSubMode, HunterMotion, NextDestRule,
    OuroborosReward, OverpayPenalty, RivalMotion, RivalSanctuaryMode, SoloArchetypeConfig,
    SoloConfig, SoloLuckMode, StrikeSeverity,
};
pub use engine::{
    apply_action, apply_action_mut, create_solo_game, get_all_legal_actions, get_legal_actions,
    is_power_live,
};
pub use invariants::assert_solo_invariants;
pub use types::{
    AfterSoloMove, ArchetypeState, MoveKind, SoloAction, SoloActor, SoloDefeatReason,
    SoloOutcome, SoloPhase, SoloState, SoloTelemetry, SplitMix64,
};
