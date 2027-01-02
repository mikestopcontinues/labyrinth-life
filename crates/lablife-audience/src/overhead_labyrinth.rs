//! Labyrinth Life 14-axis adapter into the game-agnostic [`CognitiveOverhead`] model.
//!
//! Honors Mike's binding **double-sided hex-card tracker constraint**: any score tracker must fit
//! inside the hex-card box as a single double-sided hexagonal card (no per-player-count printed
//! score tracks with sliding chapter markers), while target points vary across `2P..=5P`.
//!
//! Key v9 invariants:
//! - [`LABYRINTH_INTRINSIC_CHASSIS_WEIGHT`] (`2.06`) is frozen strictly independent of rules
//!   clutter in BOTH CQR and Coalition so extra clauses/upkeep can never earn cross-sectional BGG
//!   weight credit.
//! - All 5 `sanctuary_mode` scopes share strictly identical `0.0` relative overhead until human
//!   playtesting compares perimeter vs. single-card shield memory burden.
//! - All 3 non-Sanctuary `luck` variants share strictly identical `0.0` relative overhead.
//! - `chapters_mode` increases monotonically:
//!   `three-act-33-66 > late-twist-66 > midlife-50 > off`.

use crate::axes::{RulesetAxes, try_build_ruleset_from_axes};
use crate::error::AudienceResult;
use crate::overhead::CognitiveOverhead;
use lablife_core::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GoalSwapMode,
    HazardMoveMode, PhilosophyMode, RulesetSpec, SideHustleMode, StealthMode,
};

/// Intrinsic structural BGG weight of Labyrinth Life's 16-power multi-use hex chassis:
/// `1.50` base + `0.025 * 16` powers + `0.11` turn-order choice + `0.05` two physical-only
/// hazard deduction channels = `2.06`.
///
/// Frozen in both CQR and Coalition so optional-rule clutter never buys survivorship-bias credit.
pub const LABYRINTH_INTRINSIC_CHASSIS_WEIGHT: f64 = 2.06;

/// Shared core teach time (minutes) before optional-axis clauses:
/// `3.20` core loop + `0.09 * 16` powers + `0.45` turn-order choice - `0.15` optional power use
/// = `4.94` minutes.
pub const LABYRINTH_BASE_TEACH_MINUTES: f64 = 4.94;

fn philosophy_equivalent_goal_swap(phil: Option<PhilosophyMode>) -> Option<GoalSwapMode> {
    match phil {
        None => None,
        Some(PhilosophyMode::DiscardBlindTop) => Some(GoalSwapMode::BlindTop),
        Some(PhilosophyMode::DiscardDraw2Pick1) => Some(GoalSwapMode::Draw2Pick1),
        Some(PhilosophyMode::DiscardDraw1Hand) => Some(GoalSwapMode::Draw1PickHand),
        Some(PhilosophyMode::KeepGoalHand) => Some(GoalSwapMode::KeepGoalHand),
    }
}

/// Computes the canonical [`CognitiveOverhead`] for a validated [`RulesetSpec`].
///
/// Shared identically by both Coalition and CQR v3 (`proj-v9-rules-v13`).
#[must_use]
pub fn labyrinth_cognitive_overhead(ruleset: &RulesetSpec) -> CognitiveOverhead {
    let mut ov = CognitiveOverhead::default();

    // 1. Board topology: pm18 requires a separate 37-hex rimmed mat beyond the hex-card stack;
    //    turn speed stays identical (0.0 extra sec/turn) per playmat neutrality contract.
    match ruleset.board {
        BoardTopology::Open => {}
        BoardTopology::Playmat18 => {
            ov.teach_clauses_min += 0.08;
            ov.setup_and_component_burden += 0.14;
        }
    }

    // 2. Hazard movement: ricochet adds continuation rule and mid-move remaining-step tracking.
    match ruleset.hazard_move {
        HazardMoveMode::Stop => {}
        HazardMoveMode::Ricochet => {
            ov.teach_clauses_min += 0.30;
            ov.per_turn_upkeep += 0.06;
            ov.memory_and_arithmetic += 0.05;
            ov.extra_sec_per_turn_4p += 0.6;
        }
    }

    // 3. Fresh-hex scoring: remembering every card entered earlier this turn without breadcrumbs.
    match ruleset.fresh_hex {
        FreshHexMode::Off => {}
        FreshHexMode::OncePerTurn => {
            ov.teach_clauses_min += 0.15;
            ov.memory_and_arithmetic += 0.12;
            ov.extra_sec_per_turn_4p += 0.5;
        }
    }

    // 4. Void goal swap draw policy (keep-goal-hand moves a public card into hidden hand).
    match ruleset.goal_swap {
        GoalSwapMode::BlindTop => {
            ov.teach_clauses_min += 0.05;
        }
        GoalSwapMode::Draw2Pick1 => {
            ov.teach_clauses_min += 0.15;
            ov.per_turn_upkeep += 0.04;
            ov.extra_sec_per_turn_4p += 0.5;
        }
        GoalSwapMode::Draw1PickHand => {
            ov.teach_clauses_min += 0.18;
            ov.per_turn_upkeep += 0.04;
            ov.extra_sec_per_turn_4p += 0.6;
        }
        GoalSwapMode::KeepGoalHand => {
            ov.teach_clauses_min += 0.22;
            ov.per_turn_upkeep += 0.04;
            ov.memory_and_arithmetic += 0.09;
            ov.extra_sec_per_turn_4p += 0.7;
        }
    }

    // 5. Sanctuary slot & scope: uniform printed-card-override teach/upkeep across all active
    //    slots and strictly neutral (0.0 diff) across all 5 `sanctuary_mode` scopes until human
    //    playtesting measures perimeter vs. card-shield tracking friction.
    let has_sanctuary = ruleset.defense.sanctuary_scope().is_some();
    if has_sanctuary {
        ov.teach_clauses_min += 0.20;
        ov.per_turn_upkeep += 0.04;
    }
    if matches!(ruleset.defense, DefenseSlot::Luck { .. }) {
        // Luck=Sanctuary eliminates TrimHand decisions (-1.2s/turn at 4P).
        ov.extra_sec_per_turn_4p -= 1.2;
    }

    // 6. Non-Sanctuary Philosophy variant (all 3 Luck variants remain strictly neutral at 0.0).
    let phil = ruleset.defense.philosophy_mode();
    if let Some(pm) = phil {
        match pm {
            PhilosophyMode::DiscardBlindTop => {}
            PhilosophyMode::DiscardDraw2Pick1 => {
                ov.teach_clauses_min += 0.12;
                ov.per_turn_upkeep += 0.04;
                ov.extra_sec_per_turn_4p += 0.4;
            }
            PhilosophyMode::DiscardDraw1Hand => {
                ov.teach_clauses_min += 0.16;
                ov.per_turn_upkeep += 0.04;
                ov.extra_sec_per_turn_4p += 0.5;
            }
            PhilosophyMode::KeepGoalHand => {
                ov.teach_clauses_min += 0.22;
                ov.per_turn_upkeep += 0.05;
                ov.memory_and_arithmetic += 0.11;
                ov.extra_sec_per_turn_4p += 0.6;
            }
        }
    }

    // 7. Command variant: hijack3 adds scoring-attribution exception (who claims +, who takes -).
    match ruleset.command {
        CommandMode::Canon5 | CommandMode::Canon3 => {}
        CommandMode::Hijack3 => {
            ov.teach_clauses_min += 0.28;
            ov.per_turn_upkeep += 0.05;
            ov.extra_sec_per_turn_4p += 0.4;
        }
    }

    // 8. Stealth variant: white-or-same-card adds a two-branch conditional rule.
    match ruleset.stealth {
        StealthMode::WhiteOnly => {}
        StealthMode::SameCardOnly => {
            ov.teach_clauses_min += 0.05;
        }
        StealthMode::LocalTeleport => {
            ov.teach_clauses_min += 0.10;
        }
        StealthMode::WhiteOrSameCard => {
            ov.teach_clauses_min += 0.15;
            ov.extra_sec_per_turn_4p += 0.2;
        }
    }

    // 9. Charm variant: peeking introduces hidden-information memory; peek-and-swap overrides flip.
    match ruleset.charm {
        CharmMode::FlipOnly => {}
        CharmMode::FlipAndPeek => {
            ov.teach_clauses_min += 0.18;
            ov.per_turn_upkeep += 0.05;
            ov.memory_and_arithmetic += 0.10;
            ov.extra_sec_per_turn_4p += 0.8;
        }
        CharmMode::PeekAndSwap => {
            ov.teach_clauses_min += 0.26;
            ov.per_turn_upkeep += 0.08;
            ov.memory_and_arithmetic += 0.12;
            ov.extra_sec_per_turn_4p += 1.1;
        }
    }

    // 10. Chapters milestones under the double-sided hex-card tracker constraint:
    //     no player-count-specific sliding chapter pegs -> dynamic 2P-5P mental arithmetic
    //     plus mid-game draw2-pick1 pauses and off-turn Command pivot queuing.
    //     Strict monotonicity: three-act-33-66 > late-twist-66 > midlife-50 > off.
    match ruleset.chapters {
        ChaptersMode::Off => {}
        ChaptersMode::Midlife50 => {
            ov.teach_clauses_min += 0.35;
            ov.per_turn_upkeep += 0.08;
            ov.memory_and_arithmetic += 0.10;
            ov.extra_sec_per_turn_4p += 0.8;
        }
        ChaptersMode::LateTwist66 => {
            ov.teach_clauses_min += 0.38;
            ov.per_turn_upkeep += 0.08;
            ov.memory_and_arithmetic += 0.14;
            ov.extra_sec_per_turn_4p += 0.8;
        }
        ChaptersMode::ThreeAct3366 => {
            ov.teach_clauses_min += 0.52;
            ov.per_turn_upkeep += 0.15;
            ov.memory_and_arithmetic += 0.24;
            ov.extra_sec_per_turn_4p += 1.4;
        }
    }

    // 11. Side Hustle: asymmetric single-power free follow-up exception.
    match ruleset.side_hustle {
        SideHustleMode::Off => {}
        SideHustleMode::LuckOnly | SideHustleMode::KnowHowOnly => {
            ov.teach_clauses_min += 0.32;
            ov.per_turn_upkeep += 0.09;
            ov.extra_sec_per_turn_4p += 1.0;
        }
        SideHustleMode::GreedOnly => {
            ov.teach_clauses_min += 0.36;
            ov.per_turn_upkeep += 0.11;
            ov.extra_sec_per_turn_4p += 1.2;
        }
    }

    // 12. Greed Reinvention: additional goal-swap trigger inside Greed bonus play.
    if ruleset.greed_reinvention {
        ov.teach_clauses_min += 0.26;
        ov.per_turn_upkeep += 0.06;
        ov.extra_sec_per_turn_4p += 0.6;
    }

    // --- Structural exception overlap (independent of sanctuary_mode scope!) ---
    if let Some(ph_eq) = philosophy_equivalent_goal_swap(phil)
        && ph_eq != ruleset.goal_swap
    {
        ov.exception_overlap += 0.10;
    }
    if ruleset.chapters != ChaptersMode::Off && ruleset.goal_swap != GoalSwapMode::Draw2Pick1 {
        ov.exception_overlap += 0.06;
    }
    if ruleset.greed_reinvention {
        ov.exception_overlap += 0.05;
        if has_sanctuary {
            ov.exception_overlap += 0.02;
        }
    }
    if ruleset.chapters != ChaptersMode::Off && ruleset.command == CommandMode::Hijack3 {
        ov.exception_overlap += 0.06;
    }
    if ruleset.side_hustle == SideHustleMode::GreedOnly && ruleset.greed_reinvention {
        ov.exception_overlap += 0.08;
    }
    if matches!(
        (ruleset.side_hustle, ruleset.defense),
        (SideHustleMode::KnowHowOnly, DefenseSlot::KnowHow { .. })
            | (SideHustleMode::LuckOnly, DefenseSlot::Luck { .. })
    ) {
        ov.exception_overlap += 0.05;
    }

    ov
}

/// Validates a flat 14-axis [`RulesetAxes`] tuple and computes its canonical [`CognitiveOverhead`].
pub fn labyrinth_cognitive_overhead_from_axes(
    axes: &RulesetAxes,
) -> AudienceResult<CognitiveOverhead> {
    let ruleset = try_build_ruleset_from_axes(axes)?;
    Ok(labyrinth_cognitive_overhead(&ruleset))
}
