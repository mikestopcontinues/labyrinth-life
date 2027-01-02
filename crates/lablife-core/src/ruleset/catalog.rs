use super::RulesetSpec;
use crate::axes::{AxisGroup, AxisGroupMeta, canonical_axis_catalog};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetSelectOptionSpec {
    pub value: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "control", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum RulesetFieldControl {
    Select {
        options: Vec<RulesetSelectOptionSpec>,
    },
    Boolean,
    DefenseSlot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetFieldSpec {
    pub wire_key: &'static str,
    pub group: AxisGroup,
    pub label: &'static str,
    pub description: &'static str,
    pub control: RulesetFieldControl,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RulesetFieldCatalog {
    pub groups: Vec<AxisGroupMeta>,
    pub fields: Vec<RulesetFieldSpec>,
    pub canonical_defaults: RulesetSpec,
}

fn opt(
    value: &'static str,
    label: &'static str,
    description: &'static str,
) -> RulesetSelectOptionSpec {
    RulesetSelectOptionSpec {
        value,
        label,
        description,
    }
}

fn select_field(
    wire_key: &'static str,
    group: AxisGroup,
    label: &'static str,
    description: &'static str,
    options: Vec<RulesetSelectOptionSpec>,
) -> RulesetFieldSpec {
    RulesetFieldSpec {
        wire_key,
        group,
        label,
        description,
        control: RulesetFieldControl::Select { options },
    }
}

/// Canonical catalog covering all 11 fields of the algebraic `RulesetSpec` (`v4`).
#[must_use]
pub fn canonical_ruleset_field_catalog() -> RulesetFieldCatalog {
    let fields = vec![
        select_field(
            "board",
            AxisGroup::TablePlaymat,
            "Board Topology",
            "Open unbounded table vs. bounded 37-hex Playmat with 18 full rim loops.",
            vec![
                opt(
                    "open",
                    "Open Table",
                    "Unbounded hex grid with no perimeter rim.",
                ),
                opt(
                    "pm18",
                    "Playmat (18 Loops)",
                    "Radius-3 37-hex mat with 18 full perimeter U-turn loops.",
                ),
            ],
        ),
        select_field(
            "hazardMove",
            AxisGroup::MovementHazards,
            "Hazard Movement",
            "Explorer movement behavior when hitting a dead-end wall or void edge.",
            vec![
                opt("stop", "Stop", "Movement ends on hitting a wall or void."),
                opt(
                    "ricochet",
                    "Bounce Both",
                    "Explorer bounces off walls and void edges and continues moving.",
                ),
            ],
        ),
        select_field(
            "freshHex",
            AxisGroup::MovementHazards,
            "Fresh-Hex Scoring",
            "Whether re-entering the same card in one turn can score Goal matches again.",
            vec![
                opt(
                    "off",
                    "Re-score Hexes",
                    "Every card entry during movement scores normally.",
                ),
                opt(
                    "once-per-turn",
                    "Once per Turn",
                    "Matching hexes score +3 only the first time you enter them each turn.",
                ),
            ],
        ),
        select_field(
            "goalSwap",
            AxisGroup::MovementHazards,
            "Void Goal Swap",
            "Replacement draw rule when optionally swapping your Goal on a Void edge.",
            vec![
                opt(
                    "blind-top",
                    "Blind Top",
                    "Swap directly with the top card of the draw pile.",
                ),
                opt(
                    "draw2-pick1",
                    "Draw 2, Pick 1",
                    "Draw 2 cards, keep 1 as your new Goal, discard the other.",
                ),
                opt(
                    "draw1-pick-hand",
                    "Draw 1, Pick from Hand",
                    "Draw 1 card into hand, then choose any card in hand as your new Goal.",
                ),
                opt(
                    "keep-goal-hand",
                    "Keep Goal in Hand",
                    "Take your current Goal into your hand and pick a different card from your hand as your new Goal.",
                ),
            ],
        ),
        RulesetFieldSpec {
            wire_key: "defense",
            group: AxisGroup::Powers,
            label: "Defense & Sanctuary Slot",
            description: "Algebraic assignment coupling Sanctuary slot, Sanctuary scope, Luck, and Philosophy.",
            control: RulesetFieldControl::DefenseSlot,
        },
        select_field(
            "command",
            AxisGroup::Powers,
            "Command Variant",
            "Step budget and hijack scoring rule for the Command power.",
            vec![
                opt(
                    "canon5",
                    "Canonical 5",
                    "Move an opponent up to 5 steps with normal scoring.",
                ),
                opt(
                    "canon3",
                    "Canonical 3",
                    "Move an opponent up to 3 steps with normal scoring.",
                ),
                opt(
                    "hijack3",
                    "Hijack 3",
                    "Move an opponent up to 3 steps; you claim positive score gains.",
                ),
            ],
        ),
        select_field(
            "stealth",
            AxisGroup::Powers,
            "Stealth Variant",
            "Shortcut or teleport scope granted by the Stealth power.",
            vec![
                opt(
                    "white-only",
                    "Whitespace Only",
                    "Shortcut across adjacent whitespace gaps between cards.",
                ),
                opt(
                    "white-or-same-card",
                    "Whitespace or Same Card",
                    "Use whitespace shortcut when available, else jump within the same card.",
                ),
                opt(
                    "same-card-only",
                    "Same Card Only",
                    "Teleport to another space on your current card.",
                ),
                opt(
                    "local-teleport",
                    "Local Teleport",
                    "Teleport to another space on your card or any adjacent card.",
                ),
            ],
        ),
        select_field(
            "charm",
            AxisGroup::Powers,
            "Charm Variant",
            "Opponent-disruption effect of the Charm power.",
            vec![
                opt(
                    "flip-only",
                    "Flip Only",
                    "Flip an opponent's explorer direction.",
                ),
                opt(
                    "peek-and-swap",
                    "Peek & Swap",
                    "Look at an opponent's hand and optionally swap 1 card (replaces flip).",
                ),
                opt(
                    "flip-and-peek",
                    "Flip & Peek",
                    "Flip an opponent's explorer direction and inspect their hand.",
                ),
            ],
        ),
        select_field(
            "chapters",
            AxisGroup::ScoringEndgame,
            "Chapters Milestones",
            "One-way proportional Goal pivots across the score track.",
            vec![
                opt("off", "Off", "No automatic milestone pivots."),
                opt(
                    "midlife-50",
                    "Midlife (50%)",
                    "One Goal pivot at 50% of target.",
                ),
                opt(
                    "late-twist-66",
                    "Late Twist (66%)",
                    "One Goal pivot at 66% of target.",
                ),
                opt(
                    "three-act-33-66",
                    "Three-Act (33% & 66%)",
                    "Two symmetric Goal pivots at 33% and 66% of target.",
                ),
            ],
        ),
        select_field(
            "sideHustle",
            AxisGroup::Powers,
            "Side Hustle",
            "Optional free follow-up granting the played card's other power.",
            vec![
                opt("off", "Off", "Cards trigger only one power."),
                opt(
                    "luck-only",
                    "Luck Only",
                    "Luck grants the card's other power.",
                ),
                opt(
                    "know-how-only",
                    "Know-How Only",
                    "Know-How grants the card's other power.",
                ),
                opt(
                    "greed-only",
                    "Greed Only",
                    "Greed grants the card's other power after bonus.",
                ),
            ],
        ),
        RulesetFieldSpec {
            wire_key: "greedReinvention",
            group: AxisGroup::Powers,
            label: "Greed Reinvention",
            description: "Allows a Greed bonus play to swap a hand card directly into your Goal.",
            control: RulesetFieldControl::Boolean,
        },
    ];

    RulesetFieldCatalog {
        groups: canonical_axis_catalog().groups,
        fields,
        canonical_defaults: RulesetSpec::canonical(),
    }
}
