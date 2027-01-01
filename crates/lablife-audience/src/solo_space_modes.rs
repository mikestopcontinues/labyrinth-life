//! Twin Sightline and Grand Tour axis metadata for the canonical Wave-6.5 solo factor space.

use super::solo_space::{
    SHARED_BURN_CARDS, SoloWave6AxisDef, SoloWave6OptionDef, SoloWave6PairDef, opt,
};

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
        "Straight sightline",
        "Twins along an unbroken straight line share goals",
    ),
    opt(
        "cross-twin",
        "Orbit link (2–3 hexes)",
        "Twins 2–3 hexes apart share each other's goals",
    ),
];
const TOY_COLLISION: [SoloWave6OptionDef; 2] = [
    opt(
        "swap-goals",
        "Swap goals",
        "Bumping Twins swaps their active goals (once per turn)",
    ),
    opt(
        "lose-life",
        "Cost life / card",
        "Bumping Twins costs 1 life (or discards 1 deck card)",
    ),
];
const TOY_ZERO_DEATH_BURN: [SoloWave6OptionDef; 3] = [
    opt("0", "3 shared lives", "Lose 1 life on a stall or collision"),
    opt(
        "1",
        "Deck clock (−1 card)",
        "No lives; discard 1 deck card on a stall",
    ),
    opt(
        "2",
        "Deck clock (−2 cards)",
        "No lives; discard 2 deck cards on a stall",
    ),
];
const TOY_FOLLOW_STEPS: [SoloWave6OptionDef; 4] = [
    opt("2", "2 steps", "Tight follow reach"),
    opt("3", "3 steps", "Balanced 5-lead / 3-follow cadence"),
    opt("4", "4 steps", "Flexible spacing"),
    opt("5", "5 steps", "Equal 5/5 twin movement"),
];
const TOY_MUSE: [SoloWave6OptionDef; 2] = [
    opt("false", "Off", "No tilted Muse card"),
    opt(
        "true",
        "Twin Muse bonus",
        "Finishing a goal matching the Muse card gives the other Twin +1 hit",
    ),
];
const TOY_QUOTA: [SoloWave6OptionDef; 4] = [
    opt("3", "3 each", "Quick 6-goal game"),
    opt("4", "4 each", "Standard 8-goal game"),
    opt("5", "5 each", "Long 10-goal game"),
    opt("6", "6 each", "Marathon 12-goal game"),
];

pub(crate) const THE_OTHER_YOU_AXES: [SoloWave6AxisDef; 7] = [
    SoloWave6AxisDef {
        name: "deck_size",
        label: "Solo deck size",
        group: "Shared",
        description: "Cards in the draw deck before time runs out.",
        options: &TOY_DECK_SIZE,
    },
    SoloWave6AxisDef {
        name: "synergy",
        label: "Shared-goal link",
        group: "Mode Rules",
        description: "How the two Twins align to credit both goals at once.",
        options: &TOY_SYNERGY,
    },
    SoloWave6AxisDef {
        name: "collision_rule",
        label: "When Twins meet",
        group: "Mode Rules",
        description: "What happens if one Twin steps onto the other's card.",
        options: &TOY_COLLISION,
    },
    SoloWave6AxisDef {
        name: "zero_death_burn_cards",
        label: "Lives vs deck clock",
        group: "Threat & Pace",
        description: "Share 3 lives or play purely against the draw deck with stall discards.",
        options: &TOY_ZERO_DEATH_BURN,
    },
    SoloWave6AxisDef {
        name: "follow_steps",
        label: "Follow Twin steps",
        group: "Threat & Pace",
        description: "Steps the second Twin takes after the Lead Twin moves 5.",
        options: &TOY_FOLLOW_STEPS,
    },
    SoloWave6AxisDef {
        name: "muse_on_bank",
        label: "Twin Muse card",
        group: "Mode Rules",
        description: "Finishing a goal matching the tilted Muse card gives the other Twin +1 hit.",
        options: &TOY_MUSE,
    },
    SoloWave6AxisDef {
        name: "goal_quota_each",
        label: "Goals per Twin",
        group: "Threat & Pace",
        description: "Goals each Twin must finish to win.",
        options: &TOY_QUOTA,
    },
];

pub(crate) const THE_OTHER_YOU_INTERACTIONS: [SoloWave6PairDef; 3] = [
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
    opt(
        "wandering",
        "Wandering Patron",
        "Patron steps forward along its arrow, turning clockwise if blocked",
    ),
    opt(
        "rotate-60",
        "Spin in place (60°)",
        "Patron stays put and rotates 60° clockwise",
    ),
];
const PT_DIVA_SELFIE: [SoloWave6OptionDef; 2] = [
    opt("false", "Off", "Commissions stay open until you claim them"),
    opt(
        "true",
        "Selfie turnover",
        "Landing on a matching hex discards and refills that commission",
    ),
];
const PT_SCORING: [SoloWave6OptionDef; 4] = [
    opt(
        "strict",
        "Adjacent 1 / Vista 2",
        "1 pt adjacent, 2 pts at 2+ hexes (same as max 2)",
    ),
    opt(
        "dual-lens",
        "Dual lens (+3 pair)",
        "1–2 pts by distance, or 3 pts if both hexes cover both powers",
    ),
    opt(
        "panorama-2",
        "Distance (max 2)",
        "Score 1–2 pts equal to sightline distance",
    ),
    opt(
        "panorama-3",
        "Distance (max 3)",
        "Score 1–3 pts equal to sightline distance",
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
    opt("false", "Off", "No tilted Taste card"),
    opt(
        "true",
        "Patron's Taste (+1)",
        "+1 bonus point when a commission matches the tilted Taste card",
    ),
];

pub(crate) const PATRON_TOUR_AXES: [SoloWave6AxisDef; 8] = [
    SoloWave6AxisDef {
        name: "deck_size",
        label: "Solo deck size",
        group: "Shared",
        description: "Cards in the draw deck before time runs out.",
        options: &PT_DECK_SIZE,
    },
    SoloWave6AxisDef {
        name: "motion",
        label: "Patron movement",
        group: "Mode Rules",
        description: "How the Patron moves or turns at end of turn.",
        options: &PT_MOTION,
    },
    SoloWave6AxisDef {
        name: "diva_selfie",
        label: "Selfie turnover",
        group: "Threat & Pace",
        description: "When the Patron steps on a matching hex, that commission cycles out.",
        options: &PT_DIVA_SELFIE,
    },
    SoloWave6AxisDef {
        name: "scoring",
        label: "Sightline scoring",
        group: "Mode Rules",
        description: "Points awarded when you bank a commission inside the Patron's sightline.",
        options: &PT_SCORING,
    },
    SoloWave6AxisDef {
        name: "open_commissions",
        label: "Open commissions",
        group: "Mode Rules",
        description: "Face-up commission cards beside the maze.",
        options: &PT_COMMISSIONS,
    },
    SoloWave6AxisDef {
        name: "target_points",
        label: "Target score",
        group: "Threat & Pace",
        description: "Points needed to finish The Grand Tour.",
        options: &PT_TARGET_POINTS,
    },
    SoloWave6AxisDef {
        name: "taste_persona",
        label: "Patron's Taste card",
        group: "Mode Rules",
        description: "+1 bonus point when a banked commission matches the tilted Taste card.",
        options: &PT_TASTE,
    },
    SoloWave6AxisDef {
        name: "restless_burn_cards",
        label: "Stall penalty",
        group: "Shared",
        description: "Deck cards discarded if you stay on the same hex 2 turns in a row.",
        options: &SHARED_BURN_CARDS,
    },
];

pub(crate) const PATRON_TOUR_FORBIDDEN: [SoloWave6PairDef; 1] =
    [("motion", "rotate-60", "diva_selfie", "true")];

pub(crate) const PATRON_TOUR_INTERACTIONS: [SoloWave6PairDef; 3] = [
    ("scoring", "panorama-3", "diva_selfie", "true"),
    ("scoring", "panorama-2", "open_commissions", "4"),
    ("scoring", "dual-lens", "taste_persona", "true"),
];
