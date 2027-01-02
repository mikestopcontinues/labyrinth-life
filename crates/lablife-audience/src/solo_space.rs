//! Canonical pure, zero-I/O Labyrinth Life Wave-6.5 4-mode solo factor space schema and UI
//! metadata, shared as the single source of truth across `lablife-solo-train` and `lablife-labd`
//! (`43,200` coherent cells across 4 modes; shared axes `["deck_size", "restless_burn_cards"]`).

use super::solo_space_modes::{
    PATRON_TOUR_AXES, PATRON_TOUR_FORBIDDEN, PATRON_TOUR_INTERACTIONS, THE_OTHER_YOU_AXES,
    THE_OTHER_YOU_INTERACTIONS,
};
pub use super::solo_space_parse::{solo_config_json_to_wave6_key, solo_config_json_to_wave6_parts};
use serde::{Deserialize, Serialize};

pub const MODE_SHADOW_HUNT: &str = "shadow-hunt";
pub const MODE_USURPERS_WAKE: &str = "usurpers-wake";
pub const MODE_THE_OTHER_YOU: &str = "the-other-you";
pub const MODE_PATRON_TOUR: &str = "patron-tour";

pub const SOLO_WAVE6_MODE_IDS: [&str; 4] = [
    MODE_SHADOW_HUNT,
    MODE_USURPERS_WAKE,
    MODE_THE_OTHER_YOU,
    MODE_PATRON_TOUR,
];

pub const SOLO_WAVE6_SHARED_AXES: [&str; 2] = ["deck_size", "restless_burn_cards"];

/// Canonical default sampler parameters matching Wave-6 Bayes exploration defaults.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloWave6SamplerDefaults {
    pub screen_budget: usize,
    pub promote_budget: usize,
    pub min_per_mode_screen: usize,
    pub frontier_alpha: f64,
}

#[must_use]
pub const fn solo_wave6_default_sampler_config() -> SoloWave6SamplerDefaults {
    SoloWave6SamplerDefaults {
        screen_budget: 12,
        promote_budget: 4,
        min_per_mode_screen: 1,
        frontier_alpha: 0.65,
    }
}

/// One selectable axis level with human-readable UI metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloWave6OptionDef {
    pub value: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
}

/// One declarative axis inside a solo mode slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloWave6AxisDef {
    pub name: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub description: &'static str,
    pub options: &'static [SoloWave6OptionDef],
}

/// Pairwise `(axis_a, level_a, axis_b, level_b)` constraint or interaction tuple.
pub type SoloWave6PairDef = (&'static str, &'static str, &'static str, &'static str);

/// One named solo mode slice inside the canonical Wave-6 factor space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloWave6ModeDef {
    pub mode_id: &'static str,
    pub label: &'static str,
    pub short_description: &'static str,
    pub axes: &'static [SoloWave6AxisDef],
    pub forbidden_pairs: &'static [SoloWave6PairDef],
    pub interactions: &'static [SoloWave6PairDef],
}

/// Complete canonical Wave-6.5 4-mode solo factor space descriptor (`43,200` coherent cells).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoloWave6SpaceDef {
    pub modes: &'static [SoloWave6ModeDef],
    pub shared_axes: &'static [&'static str],
}

pub(crate) const fn opt(
    value: &'static str,
    label: &'static str,
    hint: &'static str,
) -> SoloWave6OptionDef {
    SoloWave6OptionDef { value, label, hint }
}

// ---- Shadow Hunt ----
const SH_DECK_SIZE: [SoloWave6OptionDef; 6] = [
    opt("24", "24 cards", "Tight, urgent clock"),
    opt("25", "25 cards", "Compact tactical clock"),
    opt("26", "26 cards", "Brisk pace"),
    opt("28", "28 cards", "Balanced standard clock"),
    opt("30", "30 cards", "Generous setup window"),
    opt("32", "32 cards", "Long tactical arc"),
];
const SH_HUNTER_MOTION: [SoloWave6OptionDef; 3] = [
    opt(
        "always-1",
        "Steps 1 toward you",
        "Hunter advances 1 card closer every turn",
    ),
    opt(
        "clockwork-pursue",
        "Follow arrow or pivot",
        "Steps along its gaze or pivots toward you",
    ),
    opt(
        "score-1",
        "Steps after you score",
        "Advances 1 card only on turns you score",
    ),
];
const SH_TARGET_POINTS: [SoloWave6OptionDef; 5] = [
    opt("6", "6 pts", "Ultra-brisk sprint"),
    opt("7", "7 pts", "Quick sprint"),
    opt("8", "8 pts", "Short target"),
    opt("9", "9 pts", "Balanced target"),
    opt("10", "10 pts", "Demanding target"),
];
const SH_TORCHES: [SoloWave6OptionDef; 3] = [
    opt("2", "2 torches", "Razor-thin margin"),
    opt("3", "3 torches", "Classic resilience"),
    opt("4", "4 torches", "Forgiving buffer"),
];
const SH_GOAL_ENTRIES: [SoloWave6OptionDef; 2] = [
    opt(
        "1",
        "1 visit",
        "Entering a matching hex banks the goal right away",
    ),
    opt(
        "2",
        "2 visits",
        "Requires 2 matching entries to bank a goal",
    ),
];
const SH_OPEN_GOALS: [SoloWave6OptionDef; 2] = [
    opt("2", "2 open goals", "Tighter routing choices"),
    opt("3", "3 open goals", "Wider opportunistic routing"),
];
const SH_STALKER_STUN: [SoloWave6OptionDef; 2] = [
    opt("false", "Off", "No Stalker card"),
    opt(
        "true",
        "Stun 1 turn",
        "Banking a goal matching the tilted Stalker card stuns the Hunter",
    ),
];
const SH_STRIKE_SEVERITY: [SoloWave6OptionDef; 2] = [
    opt("torch-only", "Lose 1 torch", "Hunter strike costs 1 torch"),
    opt(
        "torch-minus1",
        "Lose 1 torch & 1 pt",
        "Hunter strike costs 1 torch and 1 point",
    ),
];

const SHADOW_HUNT_AXES: [SoloWave6AxisDef; 8] = [
    SoloWave6AxisDef {
        name: "deck_size",
        label: "Solo deck size",
        group: "Shared",
        description: "Cards in the draw deck before time runs out.",
        options: &SH_DECK_SIZE,
    },
    SoloWave6AxisDef {
        name: "hunter_motion",
        label: "Hunter movement",
        group: "Threat & Pace",
        description: "How the Hunter moves across the maze at end of turn.",
        options: &SH_HUNTER_MOTION,
    },
    SoloWave6AxisDef {
        name: "target_points",
        label: "Target score",
        group: "Threat & Pace",
        description: "Points needed to win.",
        options: &SH_TARGET_POINTS,
    },
    SoloWave6AxisDef {
        name: "torches",
        label: "Starting torches",
        group: "Threat & Pace",
        description: "Strikes or stalls you can survive before losing.",
        options: &SH_TORCHES,
    },
    SoloWave6AxisDef {
        name: "goal_entries_to_bank",
        label: "Visits per goal",
        group: "Mode Rules",
        description: "Matching hex entries needed to finish an open goal.",
        options: &SH_GOAL_ENTRIES,
    },
    SoloWave6AxisDef {
        name: "open_goal_count",
        label: "Open goals",
        group: "Mode Rules",
        description: "Face-up goal cards beside the maze.",
        options: &SH_OPEN_GOALS,
    },
    SoloWave6AxisDef {
        name: "stalker_stun_on_match",
        label: "Stalker stun",
        group: "Mode Rules",
        description: "Banking a hex matching the tilted Stalker card stuns the Hunter for 1 turn.",
        options: &SH_STALKER_STUN,
    },
    SoloWave6AxisDef {
        name: "strike_severity",
        label: "Strike penalty",
        group: "Threat & Pace",
        description: "Penalty when caught on the Hunter or inside its straight gaze.",
        options: &SH_STRIKE_SEVERITY,
    },
];

const SHADOW_HUNT_INTERACTIONS: [SoloWave6PairDef; 3] = [
    ("target_points", "10", "deck_size", "24"),
    ("target_points", "7", "torches", "2"),
    ("goal_entries_to_bank", "2", "target_points", "10"),
];

// ---- Usurper's Wake / Auditor's Spotlight ----
const UW_DECK_SIZE: [SoloWave6OptionDef; 6] = [
    opt("28", "28 cards", "Short duel clock"),
    opt("30", "30 cards", "Balanced duel clock"),
    opt("32", "32 cards", "Room to contest claims"),
    opt("34", "34 cards", "Extended race"),
    opt("36", "36 cards", "Deep duel arc"),
    opt("38", "38 cards", "Marathon market duel"),
];
const UW_EROSION: [SoloWave6OptionDef; 2] = [
    opt("none", "Intact maze", "Cards stay on the table"),
    opt(
        "wake-collapse",
        "Crumbling tiles",
        "Claimed cards crumble into gaps when you step off",
    ),
];
const UW_RIVAL_BOARD_MODE: [SoloWave6OptionDef; 3] = [
    opt(
        "gap-pause",
        "Pause at gaps",
        "Pauses and turns clockwise when facing an empty gap or edge",
    ),
    opt(
        "advance",
        "Step & turn",
        "Steps forward along its arrow, turning clockwise if blocked",
    ),
    opt(
        "seek-fast",
        "Direct chase",
        "Chases matching target hexes along the shortest path",
    ),
];
const UW_WIN_RACE: [SoloWave6OptionDef; 6] = [
    opt("9", "9 points", "Fast player finish"),
    opt("10", "10 points", "Standard finish"),
    opt("11", "11 points", "Challenging finish"),
    opt("12", "12 points", "Long climb"),
    opt("13", "13 points", "Extended climb"),
    opt("14", "14 points", "Marathon climb"),
];
const UW_RIVAL_RACE: [SoloWave6OptionDef; 4] = [
    opt("3", "3 claims", "Very aggressive Auditor clock"),
    opt("4", "4 claims", "Tight Auditor race"),
    opt("5", "5 claims", "Balanced Auditor race"),
    opt("6", "6 claims", "Lenient Auditor race"),
];
const UW_RIVAL_START: [SoloWave6OptionDef; 3] = [
    opt("0", "0 claims", "Even opening"),
    opt("1", "1 claim", "Auditor opens 1 ahead"),
    opt("2", "2 claims", "Auditor opens 2 ahead"),
];
const UW_MARKET_WIDTH: [SoloWave6OptionDef; 3] = [
    opt("3", "3 cards", "Tighter shared market"),
    opt("4", "4 cards", "Broader contested market"),
    opt("5", "5 cards", "Wide open market row"),
];
const UW_OBSESSION: [SoloWave6OptionDef; 2] = [
    opt(
        "fixed-stun",
        "Obsession stun",
        "Claiming an Obsession match while contested pauses the Auditor 1 turn",
    ),
    opt("none", "Off", "No tilted Obsession card"),
];
pub(crate) const SHARED_BURN_CARDS: [SoloWave6OptionDef; 2] = [
    opt("1", "−1 card", "Discard 1 deck card on a 2-turn stall"),
    opt("2", "−2 cards", "Discard 2 deck cards on a 2-turn stall"),
];

const USURPERS_WAKE_AXES: [SoloWave6AxisDef; 9] = [
    SoloWave6AxisDef {
        name: "deck_size",
        label: "Solo deck size",
        group: "Shared",
        description: "Cards in the draw deck before time runs out.",
        options: &UW_DECK_SIZE,
    },
    SoloWave6AxisDef {
        name: "erosion",
        label: "Board erosion",
        group: "Mode Rules",
        description: "Whether cards you claim crumble into gaps when you leave them.",
        options: &UW_EROSION,
    },
    SoloWave6AxisDef {
        name: "rival_board_mode",
        label: "Auditor movement",
        group: "Threat & Pace",
        description: "How the Auditor moves across the maze at end of turn.",
        options: &UW_RIVAL_BOARD_MODE,
    },
    SoloWave6AxisDef {
        name: "win_race_target",
        label: "Your win target",
        group: "Threat & Pace",
        description: "Points you need to beat the Auditor.",
        options: &UW_WIN_RACE,
    },
    SoloWave6AxisDef {
        name: "rival_race_target",
        label: "Auditor win target",
        group: "Threat & Pace",
        description: "Market claims that let the Auditor win the race.",
        options: &UW_RIVAL_RACE,
    },
    SoloWave6AxisDef {
        name: "rival_starting_claims",
        label: "Auditor head start",
        group: "Threat & Pace",
        description: "Starting claims given to the Auditor at setup.",
        options: &UW_RIVAL_START,
    },
    SoloWave6AxisDef {
        name: "market_width",
        label: "Open market cards",
        group: "Mode Rules",
        description: "Face-up contested market cards beside the maze.",
        options: &UW_MARKET_WIDTH,
    },
    SoloWave6AxisDef {
        name: "obsession",
        label: "Auditor's Obsession",
        group: "Mode Rules",
        description: "Optional tilted Obsession card granting +3 heists and pause-on-deny.",
        options: &UW_OBSESSION,
    },
    SoloWave6AxisDef {
        name: "restless_burn_cards",
        label: "Stall penalty",
        group: "Shared",
        description: "Deck cards discarded if you stay on the same hex 2 turns in a row.",
        options: &SHARED_BURN_CARDS,
    },
];

const USURPERS_WAKE_FORBIDDEN: [SoloWave6PairDef; 1] =
    [("rival_starting_claims", "2", "rival_race_target", "3")];

const USURPERS_WAKE_INTERACTIONS: [SoloWave6PairDef; 4] = [
    ("erosion", "wake-collapse", "rival_board_mode", "gap-pause"),
    ("market_width", "4", "rival_board_mode", "seek-fast"),
    ("rival_starting_claims", "1", "rival_race_target", "4"),
    ("win_race_target", "12", "rival_race_target", "3"),
];

const SOLO_WAVE6_MODES: [SoloWave6ModeDef; 4] = [
    SoloWave6ModeDef {
        mode_id: MODE_SHADOW_HUNT,
        label: "Shadow Hunt",
        short_description: "Outmaneuver a stalking Hunter while banking open goals and +2 gaze dares.",
        axes: &SHADOW_HUNT_AXES,
        forbidden_pairs: &[],
        interactions: &SHADOW_HUNT_INTERACTIONS,
    },
    SoloWave6ModeDef {
        mode_id: MODE_USURPERS_WAKE,
        label: "Auditor's Spotlight",
        short_description: "Outrace a roaming Auditor claiming contested open market cards.",
        axes: &USURPERS_WAKE_AXES,
        forbidden_pairs: &USURPERS_WAKE_FORBIDDEN,
        interactions: &USURPERS_WAKE_INTERACTIONS,
    },
    SoloWave6ModeDef {
        mode_id: MODE_THE_OTHER_YOU,
        label: "Twin Sightline",
        short_description: "Guide two linked explorers who share goals via orbit distance or straight sightlines.",
        axes: &THE_OTHER_YOU_AXES,
        forbidden_pairs: &[],
        interactions: &THE_OTHER_YOU_INTERACTIONS,
    },
    SoloWave6ModeDef {
        mode_id: MODE_PATRON_TOUR,
        label: "The Grand Tour",
        short_description: "Lead a wandering Patron through the maze to frame commissions down its sightline.",
        axes: &PATRON_TOUR_AXES,
        forbidden_pairs: &PATRON_TOUR_FORBIDDEN,
        interactions: &PATRON_TOUR_INTERACTIONS,
    },
];

const SOLO_WAVE6_SPACE: SoloWave6SpaceDef = SoloWave6SpaceDef {
    modes: &SOLO_WAVE6_MODES,
    shared_axes: &SOLO_WAVE6_SHARED_AXES,
};

#[must_use]
pub const fn canonical_solo_wave6_space() -> &'static SoloWave6SpaceDef {
    &SOLO_WAVE6_SPACE
}
