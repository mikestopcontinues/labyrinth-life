//! Canonical pure, zero-I/O Labyrinth Life Wave-6.5 4-mode solo factor space schema and UI
//! metadata, shared as the single source of truth across `lablife-solo-train` and `lablife-labd`
//! (`43,200` coherent cells across 4 modes; shared axes `["deck_size", "restless_burn_cards"]`).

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

const fn opt(value: &'static str, label: &'static str, hint: &'static str) -> SoloWave6OptionDef {
    SoloWave6OptionDef { value, label, hint }
}

// ---- Shadow Hunt ----
const SH_DECK_SIZE: [SoloWave6OptionDef; 5] = [
    opt("24", "24 cards", "Tight, urgent clock"),
    opt("26", "26 cards", "Brisk pace"),
    opt("28", "28 cards", "Balanced standard clock"),
    opt("30", "30 cards", "Generous setup window"),
    opt("32", "32 cards", "Long tactical arc"),
];
const SH_HUNTER_MOTION: [SoloWave6OptionDef; 3] = [
    opt("always-1", "Always +1 hex", "Hunter steps every turn"),
    opt(
        "clockwork-pursue",
        "Clockwork pursue",
        "Follows gaze or pivots toward you",
    ),
    opt(
        "score-1",
        "Score-triggered",
        "Advances only after you score",
    ),
];
const SH_TARGET_POINTS: [SoloWave6OptionDef; 6] = [
    opt("6", "6 pts", "Ultra-brisk sprint"),
    opt("7", "7 pts", "Quick sprint"),
    opt("8", "8 pts", "Short target"),
    opt("9", "9 pts", "Balanced target"),
    opt("11", "11 pts", "Demanding target"),
    opt("12", "12 pts", "Marathon finish"),
];
const SH_TORCHES: [SoloWave6OptionDef; 3] = [
    opt("2", "2 torches", "Razor-thin margin"),
    opt("3", "3 torches", "Classic resilience"),
    opt("4", "4 torches", "Forgiving buffer"),
];
const SH_GOAL_ENTRIES: [SoloWave6OptionDef; 2] = [
    opt("1", "1 entry", "Single hit banks the goal"),
    opt("2", "2 entries", "Requires repeat visits to bank"),
];
const SH_OPEN_GOALS: [SoloWave6OptionDef; 2] = [
    opt("2", "2 open goals", "Tighter routing choices"),
    opt("3", "3 open goals", "Wider opportunistic routing"),
];
const SH_STALKER_STUN: [SoloWave6OptionDef; 2] = [
    opt("false", "Off", "No stun on Stalker match"),
    opt("true", "Stun 1 turn", "Matching bank stuns the Hunter"),
];
const SH_STRIKE_SEVERITY: [SoloWave6OptionDef; 2] = [
    opt("torch-only", "Torch only", "Lose 1 torch on strike"),
    opt("torch-minus1", "Torch -1 pt", "Lose 1 torch and 1 point"),
];

const SHADOW_HUNT_AXES: [SoloWave6AxisDef; 8] = [
    SoloWave6AxisDef {
        name: "deck_size",
        label: "Deck clock size",
        group: "Shared",
        description: "Draw deck size governing total turns before exhaustion.",
        options: &SH_DECK_SIZE,
    },
    SoloWave6AxisDef {
        name: "hunter_motion",
        label: "Hunter motion",
        group: "Threat & Pace",
        description: "How the Hunter moves across the maze each turn.",
        options: &SH_HUNTER_MOTION,
    },
    SoloWave6AxisDef {
        name: "target_points",
        label: "Target score",
        group: "Threat & Pace",
        description: "Points needed to escape the Hunter and win.",
        options: &SH_TARGET_POINTS,
    },
    SoloWave6AxisDef {
        name: "torches",
        label: "Starting torches",
        group: "Threat & Pace",
        description: "Hits you can absorb before losing.",
        options: &SH_TORCHES,
    },
    SoloWave6AxisDef {
        name: "goal_entries_to_bank",
        label: "Entries per goal",
        group: "Mode Rules",
        description: "Scoring entries required to bank an open goal.",
        options: &SH_GOAL_ENTRIES,
    },
    SoloWave6AxisDef {
        name: "open_goal_count",
        label: "Open goals",
        group: "Mode Rules",
        description: "Number of simultaneously active goal cards.",
        options: &SH_OPEN_GOALS,
    },
    SoloWave6AxisDef {
        name: "stalker_stun_on_match",
        label: "Stalker stun on bank",
        group: "Mode Rules",
        description: "Banking a goal matching the Stalker reserve card stuns 1 turn.",
        options: &SH_STALKER_STUN,
    },
    SoloWave6AxisDef {
        name: "strike_severity",
        label: "Strike severity",
        group: "Threat & Pace",
        description: "Penalty applied when caught inside the Hunter's gaze.",
        options: &SH_STRIKE_SEVERITY,
    },
];

const SHADOW_HUNT_INTERACTIONS: [SoloWave6PairDef; 3] = [
    ("target_points", "12", "deck_size", "24"),
    ("target_points", "7", "torches", "2"),
    ("goal_entries_to_bank", "2", "target_points", "12"),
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
    opt("none", "None", "Tiles stay on the table"),
    opt("wake-collapse", "Wake collapse", "Tiles erode in the wake"),
];
const UW_RIVAL_BOARD_MODE: [SoloWave6OptionDef; 3] = [
    opt(
        "gap-pause",
        "Gap pause",
        "Rotates at empty edges instead of stepping",
    ),
    opt(
        "advance",
        "Clockwork advance",
        "Pivots clockwise and steps in one turn",
    ),
    opt(
        "seek-fast",
        "Seek fast",
        "Shortest-path chase toward target hexes",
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
    opt("3", "3 claims", "Very aggressive rival clock"),
    opt("4", "4 claims", "Tight rival race"),
    opt("5", "5 claims", "Balanced rival race"),
    opt("6", "6 claims", "Lenient rival race"),
];
const UW_RIVAL_START: [SoloWave6OptionDef; 3] = [
    opt("0", "0 claims", "Even opening"),
    opt("1", "1 claim", "Rival opens ahead"),
    opt("2", "2 claims", "Steep opening handicap"),
];
const UW_MARKET_WIDTH: [SoloWave6OptionDef; 3] = [
    opt("3", "3 cards", "Tighter shared market"),
    opt("4", "4 cards", "Broader contested market"),
    opt("5", "5 cards", "Wide open market row"),
];
const UW_OBSESSION: [SoloWave6OptionDef; 2] = [
    opt(
        "fixed-stun",
        "Fixed stun",
        "Denying the obsession slot stuns 1 turn",
    ),
    opt("none", "None", "No obsession reserve rule"),
];
const SHARED_BURN_CARDS: [SoloWave6OptionDef; 2] = [
    opt("1", "1 card", "Mild restless burn penalty"),
    opt("2", "2 cards", "Heavy restless burn penalty"),
];

const USURPERS_WAKE_AXES: [SoloWave6AxisDef; 9] = [
    SoloWave6AxisDef {
        name: "deck_size",
        label: "Deck clock size",
        group: "Shared",
        description: "Draw deck size governing total turns before exhaustion.",
        options: &UW_DECK_SIZE,
    },
    SoloWave6AxisDef {
        name: "erosion",
        label: "Tile erosion",
        group: "Mode Rules",
        description: "Whether the Auditor collapses tiles behind it.",
        options: &UW_EROSION,
    },
    SoloWave6AxisDef {
        name: "rival_board_mode",
        label: "Rival movement",
        group: "Threat & Pace",
        description: "Navigation policy for the Auditor on the board.",
        options: &UW_RIVAL_BOARD_MODE,
    },
    SoloWave6AxisDef {
        name: "win_race_target",
        label: "Player win target",
        group: "Threat & Pace",
        description: "Points or claims needed to beat the Auditor.",
        options: &UW_WIN_RACE,
    },
    SoloWave6AxisDef {
        name: "rival_race_target",
        label: "Rival win target",
        group: "Threat & Pace",
        description: "Claims that let the Auditor win the race.",
        options: &UW_RIVAL_RACE,
    },
    SoloWave6AxisDef {
        name: "rival_starting_claims",
        label: "Rival head start",
        group: "Threat & Pace",
        description: "Starting claims awarded to the Auditor at setup.",
        options: &UW_RIVAL_START,
    },
    SoloWave6AxisDef {
        name: "market_width",
        label: "Market width",
        group: "Mode Rules",
        description: "Number of open contested cards in the market row.",
        options: &UW_MARKET_WIDTH,
    },
    SoloWave6AxisDef {
        name: "obsession",
        label: "Obsession rule",
        group: "Mode Rules",
        description: "Optional persona obsession redirect and deny-stun rule.",
        options: &UW_OBSESSION,
    },
    SoloWave6AxisDef {
        name: "restless_burn_cards",
        label: "Restless burn",
        group: "Shared",
        description: "Cards burned from the draw deck on a restless violation.",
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

// ---- The Other You / Twin Sightline ----
const TOY_DECK_SIZE: [SoloWave6OptionDef; 7] = [
    opt("20", "20 cards", "Ultra-tight sprint puzzle"),
    opt("22", "22 cards", "Tight dual-twin clock"),
    opt("24", "24 cards", "Compact dual-twin puzzle"),
    opt("26", "26 cards", "Brisk pace"),
    opt("29", "29 cards", "Mid-length benchmark"),
    opt("30", "30 cards", "Balanced margin"),
    opt("32", "32 cards", "Generous deck clock"),
];
const TOY_SYNERGY: [SoloWave6OptionDef; 2] = [
    opt(
        "twin-sightline",
        "Twin sightline",
        "Straight facing arrows share goals",
    ),
    opt(
        "cross-twin",
        "Cross-twin resonance",
        "Distance 2–3 harmonic orbit bonus",
    ),
];
const TOY_COLLISION: [SoloWave6OptionDef; 2] = [
    opt(
        "swap-goals",
        "Swap goals",
        "Bumping swaps active goals once/turn",
    ),
    opt(
        "lose-life",
        "Lose life",
        "Collision costs a shared life or burn",
    ),
];
const TOY_ZERO_DEATH_BURN: [SoloWave6OptionDef; 3] = [
    opt("0", "0 (3 lives)", "Classic 3-life loss mode"),
    opt(
        "1",
        "1 card (deck-only)",
        "No life loss; burn 1 on restless",
    ),
    opt(
        "2",
        "2 cards (deck-only)",
        "No life loss; burn 2 on restless",
    ),
];
const TOY_FOLLOW_STEPS: [SoloWave6OptionDef; 4] = [
    opt("2", "2 steps", "Tight off-lead follow limit"),
    opt("3", "3 steps", "Balanced follow limit"),
    opt("4", "4 steps", "Flexible spacing"),
    opt("5", "5 steps", "Full dual cadence"),
];
const TOY_MUSE: [SoloWave6OptionDef; 2] = [
    opt("false", "Off", "No bank-time Muse bonus"),
    opt(
        "true",
        "Muse on bank",
        "Matching reserve Muse grants sibling +1 hit",
    ),
];
const TOY_QUOTA: [SoloWave6OptionDef; 4] = [
    opt("3", "3 each", "Quick dual win"),
    opt("4", "4 each", "Short target"),
    opt("5", "5 each", "Classic quota"),
    opt("6", "6 each", "Demanding quota"),
];

const THE_OTHER_YOU_AXES: [SoloWave6AxisDef; 7] = [
    SoloWave6AxisDef {
        name: "deck_size",
        label: "Deck clock size",
        group: "Shared",
        description: "Draw deck size governing total turns before exhaustion.",
        options: &TOY_DECK_SIZE,
    },
    SoloWave6AxisDef {
        name: "synergy",
        label: "Twin synergy",
        group: "Mode Rules",
        description: "Geometry rule letting the two Twins share goals and bonus hits.",
        options: &TOY_SYNERGY,
    },
    SoloWave6AxisDef {
        name: "collision_rule",
        label: "Collision rule",
        group: "Mode Rules",
        description: "Effect when one Twin steps onto the other's hex.",
        options: &TOY_COLLISION,
    },
    SoloWave6AxisDef {
        name: "zero_death_burn_cards",
        label: "Damage / burn mode",
        group: "Threat & Pace",
        description: "Classic 3-life loss (0) vs single deck-only clock with burn penalties.",
        options: &TOY_ZERO_DEATH_BURN,
    },
    SoloWave6AxisDef {
        name: "follow_steps",
        label: "Follow steps",
        group: "Threat & Pace",
        description: "Movement budget for the non-lead Twin.",
        options: &TOY_FOLLOW_STEPS,
    },
    SoloWave6AxisDef {
        name: "muse_on_bank",
        label: "Muse on bank",
        group: "Mode Rules",
        description: "Grants the sibling Twin +1 hit when banking a Muse-matching goal.",
        options: &TOY_MUSE,
    },
    SoloWave6AxisDef {
        name: "goal_quota_each",
        label: "Goal quota each",
        group: "Threat & Pace",
        description: "Goals each Twin must complete to win.",
        options: &TOY_QUOTA,
    },
];

const THE_OTHER_YOU_INTERACTIONS: [SoloWave6PairDef; 3] = [
    ("collision_rule", "swap-goals", "muse_on_bank", "true"),
    ("follow_steps", "2", "goal_quota_each", "6"),
    ("zero_death_burn_cards", "0", "collision_rule", "lose-life"),
];

// ---- Patron Tour / The Grand Tour ----
const PT_DECK_SIZE: [SoloWave6OptionDef; 8] = [
    opt("18", "18 cards", "Sprint exhibit run"),
    opt("20", "20 cards", "Very brisk tour"),
    opt("22", "22 cards", "Compact exhibit run"),
    opt("24", "24 cards", "Fast tour"),
    opt("26", "26 cards", "Brisk pace"),
    opt("28", "28 cards", "Balanced margin"),
    opt("30", "30 cards", "Generous clock"),
    opt("32", "32 cards", "Long panoramic run"),
];
const PT_MOTION: [SoloWave6OptionDef; 2] = [
    opt("wandering", "Wandering", "Celebrity steps along its arrow"),
    opt("rotate-60", "Rotate 60°", "Lighthouse sweep in place"),
];
const PT_DIVA_SELFIE: [SoloWave6OptionDef; 2] = [
    opt("false", "Off", "Commissions remain until claimed"),
    opt(
        "true",
        "Diva selfie",
        "Wandering Patron discards matching commission",
    ),
];
const PT_SCORING: [SoloWave6OptionDef; 4] = [
    opt("strict", "Strict sightline", "1 pt portrait, 2 pt vista"),
    opt(
        "dual-lens",
        "Dual lens",
        "Adds +3 pt joint-power masterpiece",
    ),
    opt(
        "panorama-2",
        "Panorama cap 2",
        "Distance-scaled up to 2 pts",
    ),
    opt(
        "panorama-3",
        "Panorama cap 3",
        "Distance-scaled up to 3 pts",
    ),
];
const PT_COMMISSIONS: [SoloWave6OptionDef; 4] = [
    opt("2", "2 open", "Narrow commission choice"),
    opt("3", "3 open", "Standard gallery"),
    opt("4", "4 open", "Wide commission board"),
    opt("5", "5 open", "Expansive commission gallery"),
];
const PT_TARGET_POINTS: [SoloWave6OptionDef; 5] = [
    opt("10", "10 pts", "Short tour"),
    opt("11", "11 pts", "Brisk target"),
    opt("13", "13 pts", "Classic target"),
    opt("14", "14 pts", "Extended target"),
    opt("15", "15 pts", "Grand finale"),
];
const PT_TASTE: [SoloWave6OptionDef; 2] = [
    opt("false", "Off", "No reserve taste bonus"),
    opt(
        "true",
        "Taste persona",
        "+1 bonus on reserve-matching commissions",
    ),
];

const PATRON_TOUR_AXES: [SoloWave6AxisDef; 8] = [
    SoloWave6AxisDef {
        name: "deck_size",
        label: "Deck clock size",
        group: "Shared",
        description: "Draw deck size governing total turns before exhaustion.",
        options: &PT_DECK_SIZE,
    },
    SoloWave6AxisDef {
        name: "motion",
        label: "Patron motion",
        group: "Mode Rules",
        description: "How the Patron sweeps or strolls through the labyrinth.",
        options: &PT_MOTION,
    },
    SoloWave6AxisDef {
        name: "diva_selfie",
        label: "Diva selfie",
        group: "Threat & Pace",
        description: "Wandering Patron discards and refills matching open commissions.",
        options: &PT_DIVA_SELFIE,
    },
    SoloWave6AxisDef {
        name: "scoring",
        label: "Sightline scoring",
        group: "Mode Rules",
        description: "Points formula for shots framed in the Patron's sightline.",
        options: &PT_SCORING,
    },
    SoloWave6AxisDef {
        name: "open_commissions",
        label: "Open commissions",
        group: "Mode Rules",
        description: "Open commission cards available to photograph.",
        options: &PT_COMMISSIONS,
    },
    SoloWave6AxisDef {
        name: "target_points",
        label: "Target score",
        group: "Threat & Pace",
        description: "Points required to complete The Grand Tour.",
        options: &PT_TARGET_POINTS,
    },
    SoloWave6AxisDef {
        name: "taste_persona",
        label: "Taste persona",
        group: "Mode Rules",
        description: "Bonus point when a commission matches the Patron's taste card.",
        options: &PT_TASTE,
    },
    SoloWave6AxisDef {
        name: "restless_burn_cards",
        label: "Restless burn",
        group: "Shared",
        description: "Cards burned from the draw deck on a restless violation.",
        options: &SHARED_BURN_CARDS,
    },
];

const PATRON_TOUR_FORBIDDEN: [SoloWave6PairDef; 1] =
    [("motion", "rotate-60", "diva_selfie", "true")];

const PATRON_TOUR_INTERACTIONS: [SoloWave6PairDef; 3] = [
    ("scoring", "panorama-3", "diva_selfie", "true"),
    ("scoring", "panorama-2", "open_commissions", "4"),
    ("scoring", "dual-lens", "taste_persona", "true"),
];

const SOLO_WAVE6_MODES: [SoloWave6ModeDef; 4] = [
    SoloWave6ModeDef {
        mode_id: MODE_SHADOW_HUNT,
        label: "Shadow Hunt",
        short_description: "Evade a stalking Hunter's straight sightline gaze while banking goals.",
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
        short_description: "Coordinate two Twins sharing sightlines or orbit resonance to fill quotas.",
        axes: &THE_OTHER_YOU_AXES,
        forbidden_pairs: &[],
        interactions: &THE_OTHER_YOU_INTERACTIONS,
    },
    SoloWave6ModeDef {
        mode_id: MODE_PATRON_TOUR,
        label: "The Grand Tour",
        short_description: "Stage intact-labyrinth photo commissions inside a Patron's sightline.",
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
