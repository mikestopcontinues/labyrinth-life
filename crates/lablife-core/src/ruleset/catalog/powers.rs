use super::{
    RulesetFieldControl, RulesetFieldSpec, bool_field, nullable_number_field, number_field, opt,
    select_field,
};
use crate::axes::AxisGroup;

/// Power-specific `RulesetConfig` fields (18 fields).
pub(super) fn fields() -> Vec<RulesetFieldSpec> {
    vec![
        bool_field(
            "optionalPower",
            AxisGroup::Powers,
            "Optional power activation",
            "Allow declining both powers on a played card instead of being forced to use one.",
        ),
        select_field(
            "devianceMode",
            AxisGroup::Powers,
            "Deviance power",
            "Whether Deviance swaps two maze cards or activates a Sanctuary shield.",
            vec![
                opt(
                    "sanctuary",
                    "Sanctuary shield",
                    "Replaces Deviance with a protective Sanctuary until your next turn.",
                ),
                opt(
                    "swap-cards",
                    "Swap two cards (printed)",
                    "Swap two uninhabited board cards and optionally rotate them.",
                ),
            ],
        ),
        select_field(
            "knowHowMode",
            AxisGroup::Powers,
            "Know-How power",
            "Whether Know-How removes a card, removes + draws, or becomes Sanctuary.",
            vec![
                opt(
                    "remove-only",
                    "Remove card (printed)",
                    "Discard one uninhabited card from the maze.",
                ),
                opt(
                    "remove-and-draw",
                    "Remove card & draw 1",
                    "Remove an uninhabited card, then draw 1 card and trim to 3.",
                ),
                opt(
                    "sanctuary",
                    "Sanctuary shield",
                    "Replaces Know-How with a protective Sanctuary until your next turn.",
                ),
            ],
        ),
        select_field(
            "sanctuaryMode",
            AxisGroup::Powers,
            "Sanctuary scope",
            "What a Sanctuary shield protects until the caster’s next turn.",
            vec![
                opt(
                    "perimeter-and-inhabitants",
                    "7-card ring + explorers inside",
                    "Shields the 7-card neighborhood around you and every explorer standing in it.",
                ),
                opt(
                    "perimeter-only",
                    "7-card ring only",
                    "Shields the 7-card neighborhood from board mutations (no explorer shield).",
                ),
                opt(
                    "self-and-perimeter",
                    "Self + 7-card ring",
                    "Shields both your explorer and the 7-card neighborhood around you.",
                ),
                opt(
                    "self-only",
                    "Self only",
                    "Protects only your explorer from Charm and Command.",
                ),
                opt(
                    "self-or-perimeter",
                    "Choose self OR ring",
                    "Pick either explorer protection or 7-card ring protection each time.",
                ),
            ],
        ),
        select_field(
            "luckMode",
            AxisGroup::Powers,
            "Luck power",
            "How the Luck power refreshes your hand or resolves from the deck.",
            vec![
                opt(
                    "draw3-keep3",
                    "Draw 3, keep 3",
                    "Draw 3 cards, then discard down to a 3-card hand.",
                ),
                opt(
                    "sanctuary",
                    "Sanctuary shield",
                    "Repurposes Luck as the Sanctuary defensive shield power.",
                ),
                opt(
                    "draw2-keep3",
                    "Draw 2, keep 3",
                    "Draw 2 cards, then discard down to a 3-card hand.",
                ),
                opt(
                    "discard-and-draw",
                    "Replace hand (printed)",
                    "Discard your entire hand and draw fresh cards.",
                ),
                opt(
                    "top-deck-power",
                    "Flip top card power",
                    "Flip the top card of the deck and immediately use either of its powers.",
                ),
            ],
        ),
        number_field(
            "luckDrawCount",
            AxisGroup::Powers,
            "Luck replace-hand draw count",
            "Cards drawn when Luck uses the Replace Hand rule.",
            1,
            7,
            Some("cards"),
        ),
        select_field(
            "commandMode",
            AxisGroup::Powers,
            "Command scoring",
            "How points and hazards resolve when moving another player with Command.",
            vec![
                opt(
                    "canonical",
                    "Standard",
                    "Target scores and suffers hazards normally while pushed.",
                ),
                opt(
                    "positional-only",
                    "Positional only (no hazards)",
                    "Target still scores matches, while mismatch, dead-end, and void penalties are waived.",
                ),
                opt(
                    "hijack-score",
                    "Hijack score",
                    "The Command caster scores the walk against their own Goal.",
                ),
            ],
        ),
        number_field(
            "commandSteps",
            AxisGroup::Powers,
            "Command steps",
            "Steps another player’s explorer is moved when targeted by Command.",
            1,
            12,
            Some("steps"),
        ),
        bool_field(
            "commandCanWinOnOtherTurn",
            AxisGroup::Powers,
            "Command can trigger win",
            "A pushed player reaching target points during Command wins immediately.",
        ),
        select_field(
            "stealthScoring",
            AxisGroup::Powers,
            "Stealth scoring",
            "Whether Stealth scores every card crossed across white space or only the landing.",
            vec![
                opt(
                    "all-entered",
                    "All crossed cards",
                    "Score every card entered during the Stealth jump.",
                ),
                opt(
                    "destination-only",
                    "Destination only",
                    "Score only the card where the Stealth jump lands.",
                ),
            ],
        ),
        bool_field(
            "stealthAllowRevisitCard",
            AxisGroup::Powers,
            "Stealth allows card revisits",
            "Allow a Stealth shortcut to cross through the same card more than once.",
        ),
        select_field(
            "powerChainMode",
            AxisGroup::Powers,
            "Power chain loop rule",
            "Prevents infinite loops across Faith, Wit, and Lust power chains.",
            vec![
                opt(
                    "no-repeat-power",
                    "Repeats vanish (canonical)",
                    "Once a power is used in a chain, it cannot be picked again in that chain.",
                ),
                opt(
                    "no-repeat-source",
                    "No repeat source card",
                    "A chain cannot invoke the same source card twice.",
                ),
                opt(
                    "max-depth",
                    "Hard depth cap",
                    "Allow repeats up to a fixed chain depth.",
                ),
            ],
        ),
        nullable_number_field(
            "maxChainDepth",
            AxisGroup::Powers,
            "Max chain depth",
            "Hard depth limit for power chains when using Max Depth mode.",
            (1, 20),
            "Unlimited",
            Some("links"),
        ),
        nullable_number_field(
            "greedChainLimit",
            AxisGroup::Powers,
            "Greed chain cap",
            "Optional maximum number of extra Greed plays allowed in a single turn.",
            (1, 10),
            "Unlimited",
            Some("plays"),
        ),
        RulesetFieldSpec {
            wire_key: "disabledPowers",
            group: AxisGroup::Powers,
            label: "Disabled powers",
            description: "Force selected powers to fizzle for custom house rules or balance tests.",
            control: RulesetFieldControl::PowerList,
        },
        number_field(
            "sabotageCooldownTurns",
            AxisGroup::Powers,
            "Sabotage cooldown",
            "Rounds of immunity granted automatically after being hit by Charm or Command.",
            0,
            5,
            Some("rounds"),
        ),
        bool_field(
            "avatarSinglePowerGoal",
            AxisGroup::Powers,
            "Avatar 1-power goal",
            "Experimental: Goal cards score only on their primary Avatar power.",
        ),
        number_field(
            "avatarAbilityCharges",
            AxisGroup::Powers,
            "Avatar ability charges",
            "Experimental: Per-game active Avatar ability charges per player.",
            0,
            5,
            Some("charges"),
        ),
    ]
}
