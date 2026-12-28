use super::{RulesetFieldSpec, bool_field, nullable_number_field, opt, select_field};
use crate::axes::AxisGroup;

/// Wave-A/B mechanics & table-scope `RulesetConfig` fields (14 fields).
pub(super) fn fields() -> Vec<RulesetFieldSpec> {
    vec![
        bool_field(
            "greedReinvention",
            AxisGroup::Powers,
            "Greed reinvention",
            "Allows Greed to optionally swap your active Goal card instead of playing a bonus card.",
        ),
        select_field(
            "chaptersMode",
            AxisGroup::ScoringEndgame,
            "Chapters of Life",
            "Mandatory one-way Goal pivots triggered when crossing score-track milestones.",
            vec![
                opt("off", "Off", "Standard persistent Goal card."),
                opt(
                    "midlife-50",
                    "Midlife (50%)",
                    "Pivot Goal once at 50% of target.",
                ),
                opt(
                    "late-twist-66",
                    "Late twist (66%)",
                    "Pivot Goal once at 66% of target.",
                ),
                opt(
                    "three-act-33-66",
                    "Three-act (33% & 66%)",
                    "Pivot Goal twice at 33% and 66% of target.",
                ),
            ],
        ),
        select_field(
            "sideHustleMode",
            AxisGroup::Powers,
            "Side hustle",
            "Grants the played card’s paired power as a free follow-up for one designated power.",
            vec![
                opt("off", "Off", "Every card grants at most one power."),
                opt(
                    "luck-only",
                    "Luck only",
                    "Using Luck also unlocks the card’s paired power as a follow-up.",
                ),
                opt(
                    "know-how-only",
                    "Know-How only",
                    "Using Know-How also unlocks the card’s paired power as a follow-up.",
                ),
                opt(
                    "greed-only",
                    "Greed only",
                    "Using Greed also unlocks the card’s paired power as a follow-up.",
                ),
            ],
        ),
        bool_field(
            "lastLapFinale",
            AxisGroup::ScoringEndgame,
            "Last lap finale",
            "Finish the current round once any player reaches target points so all seats take equal turns.",
        ),
        bool_field(
            "midStridePlay",
            AxisGroup::TurnSetup,
            "Mid-stride play",
            "Allows pausing at any step 0–5 during movement to play a card, then resuming.",
        ),
        select_field(
            "marketMode",
            AxisGroup::TurnSetup,
            "Card draw market",
            "Replaces blind end-of-turn draw with a face-up drafting river and Zero-Click conveyor.",
            vec![
                opt(
                    "blind-deck",
                    "Blind deck",
                    "Draw blindly from top of the deck.",
                ),
                opt(
                    "open2",
                    "Open market (2)",
                    "Draft from 2 face-up cards or blind deck.",
                ),
                opt(
                    "open3",
                    "Open market (3)",
                    "Draft from 3 face-up cards or blind deck.",
                ),
            ],
        ),
        select_field(
            "creativityMode",
            AxisGroup::Powers,
            "Creativity reach",
            "Whether Creativity can swap a hand card with an Open Market card in addition to the board.",
            vec![
                opt(
                    "board-only",
                    "Board only",
                    "Swap hand card with an uninhabited board card.",
                ),
                opt(
                    "board-or-market",
                    "Board or market",
                    "Swap hand card with an uninhabited board card or an Open Market card.",
                ),
            ],
        ),
        select_field(
            "faithMode",
            AxisGroup::Powers,
            "Faith channeling",
            "Whether Faith can fall back to another live table Goal if your own Goal has no legal powers.",
            vec![
                opt(
                    "own-goal-only",
                    "Own Goal only",
                    "Channel only powers on your own Goal card.",
                ),
                opt(
                    "table-goal-fallback",
                    "Table Goal fallback",
                    "If your own Goal yields zero legal powers, channel any live Goal on the table.",
                ),
            ],
        ),
        select_field(
            "twoPlayerMode",
            AxisGroup::TurnSetup,
            "2-player mode",
            "Optional Twin Explorers mode where each player controls two interleaved explorers in 2P.",
            vec![
                opt(
                    "standard",
                    "Standard 1v1",
                    "Each player controls one explorer.",
                ),
                opt(
                    "twin-explorers-min",
                    "Twin Explorers (min)",
                    "Each player runs two explorers; team wins when the lower-scoring twin hits target.",
                ),
                opt(
                    "twin-explorers-sum",
                    "Twin Explorers (sum)",
                    "Each player runs two explorers; team wins when combined score hits target.",
                ),
            ],
        ),
        nullable_number_field(
            "boardRadiusLimit",
            AxisGroup::TablePlaymat,
            "Board radius cap",
            "Limit how many hex rings outward from center the maze may expand.",
            (1, 10),
            "Unbounded table",
            Some("rings"),
        ),
        select_field(
            "connectivityMode",
            AxisGroup::TablePlaymat,
            "Maze connectivity",
            "Path connection requirement when placing, rotating, or removing cards.",
            vec![
                opt(
                    "touched-only",
                    "Touched cards connected",
                    "Only cards touched by the action must connect to another path.",
                ),
                opt(
                    "all-cards",
                    "No isolated cards",
                    "No card anywhere on the board may be left with zero connections.",
                ),
                opt(
                    "single-component",
                    "Single connected maze",
                    "The entire maze must remain one contiguous connected component.",
                ),
            ],
        ),
        select_field(
            "placementOverflowMode",
            AxisGroup::TablePlaymat,
            "Bounded board overflow",
            "How cards are played once a bounded table has no empty legal hex slots.",
            vec![
                opt(
                    "replace-to-discard",
                    "Replace to discard",
                    "Replace an uninhabited card and send the old card to the discard pile.",
                ),
                opt(
                    "stack",
                    "Skyscraper stack",
                    "Bury the old card underneath in a stack.",
                ),
            ],
        ),
        select_field(
            "boardModifyScope",
            AxisGroup::TablePlaymat,
            "Board-mutation reach",
            "Which board cards may be targeted by Logic, Brawn, Deviance, Know-How, Creativity.",
            vec![
                opt(
                    "any-board",
                    "Any uninhabited card",
                    "Target any uninhabited, unshielded card on the table.",
                ),
                opt(
                    "adjacent-to-any-player",
                    "Adjacent to any explorer",
                    "Only modify cards adjacent to an explorer.",
                ),
                opt(
                    "adjacent-to-self",
                    "Adjacent to your explorer",
                    "Only modify cards adjacent to your own explorer.",
                ),
            ],
        ),
        select_field(
            "placementScope",
            AxisGroup::TablePlaymat,
            "Placement reach",
            "Where new cards may be placed relative to explorers.",
            vec![
                opt(
                    "any-board",
                    "Anywhere adjacent to maze",
                    "Place into any legal slot connected to the maze.",
                ),
                opt(
                    "adjacent-to-any-player",
                    "Near any explorer",
                    "Place only into slots adjacent to an explorer.",
                ),
                opt(
                    "adjacent-to-self",
                    "Near your explorer",
                    "Place only into slots adjacent to your own explorer.",
                ),
            ],
        ),
    ]
}
