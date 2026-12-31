use super::{AxisCatalog, AxisGroup, AxisGroupMeta, AxisId, AxisOptionSpec, AxisSpec};
use crate::power::Power;

fn axis_spec(
    id: AxisId,
    label: &'static str,
    short_label: &'static str,
    description: &'static str,
    power_swatch: Option<Power>,
    options: Vec<AxisOptionSpec>,
) -> AxisSpec {
    let default_value = id.rules_default();
    AxisSpec {
        id,
        short_key: id.short_key(),
        sweep_key: id.sweep_key(),
        group: id.group(),
        sweep_group: id.sweep_group(),
        label,
        short_label,
        description,
        default_value,
        rules_default: default_value,
        optional_in_sweep: id.optional_in_sweep(),
        power_swatch,
        options,
    }
}

fn opt(
    value: &'static str,
    label: &'static str,
    hint: &'static str,
    description: &'static str,
    sweep_core: bool,
) -> AxisOptionSpec {
    AxisOptionSpec {
        value,
        label,
        compact_label: None,
        hint,
        description,
        vector: None,
        power_swatch: None,
        sweep_core,
        in_sweep: true,
        aliases: Vec::new(),
    }
}

fn opt_ext(
    value: &'static str,
    label: &'static str,
    hint: &'static str,
    description: &'static str,
    sweep_core: bool,
    in_sweep: bool,
    aliases: Vec<&'static str>,
) -> AxisOptionSpec {
    AxisOptionSpec {
        value,
        label,
        compact_label: None,
        hint,
        description,
        vector: None,
        power_swatch: None,
        sweep_core,
        in_sweep,
        aliases,
    }
}

/// Canonical 4 UI groups shared across the 14-axis and 11-field `RulesetSpec` v4 catalogs.
pub fn canonical_axis_groups() -> Vec<AxisGroupMeta> {
    vec![
        AxisGroupMeta {
            id: AxisGroup::TablePlaymat,
            label: "Table & Play Mat",
            description: "Open unbounded tabletop vs. 37-hex Play Mat with 18 full rim loops.",
        },
        AxisGroupMeta {
            id: AxisGroup::MovementHazards,
            label: "Movement & Hazards",
            description: "Dead-end/void bounces, fresh-hex bonus, and Void goal swap draws.",
        },
        AxisGroupMeta {
            id: AxisGroup::Powers,
            label: "Powers",
            description: "Sanctuary slot/scope, Luck, Philosophy, Command, Stealth, Charm, Side Hustle, and Greed.",
        },
        AxisGroupMeta {
            id: AxisGroup::ScoringEndgame,
            label: "Scoring & Endgame",
            description: "Chapters proportional Goal milestones (physical-only hazards baked in).",
        },
    ]
}

/// Single canonical catalog of all 14 `v13` competition/tuning axes.
pub fn canonical_axis_catalog() -> AxisCatalog {
    let axes = vec![
        axis_spec(
            AxisId::Board,
            "Board Topology",
            "Board",
            "Open unbounded table vs. bounded 37-hex Play Mat (18 full rim loops).",
            None,
            vec![
                opt(
                    "open",
                    "Open Table",
                    "Unbounded",
                    "Unbounded hex grid with no perimeter rim.",
                    true,
                ),
                opt(
                    "pm18",
                    "Playmat (18 Loops)",
                    "PM18",
                    "Radius-3 37-hex mat with 18 rim U-turn loops.",
                    true,
                ),
            ],
        ),
        axis_spec(
            AxisId::HazardMove,
            "Hazard Movement",
            "Hazard Move",
            "Explorer movement behavior when encountering a wall or void boundary.",
            None,
            vec![
                opt(
                    "stop",
                    "Stop",
                    "Ends move",
                    "Movement stops on hitting a wall or void edge.",
                    true,
                ),
                opt(
                    "ricochet",
                    "Bounce Both",
                    "Ricochet",
                    "Explorer bounces off walls and voids and continues moving.",
                    true,
                ),
            ],
        ),
        axis_spec(
            AxisId::FreshHex,
            "Fresh-Hex Scoring",
            "Fresh Hex",
            "Whether re-entering the same card in one turn can score Goal matches again.",
            None,
            vec![
                opt(
                    "off",
                    "Re-score Hexes",
                    "Re-score",
                    "Every card entry during movement scores normally.",
                    true,
                ),
                opt(
                    "once-per-turn",
                    "Once per Turn",
                    "1×/hex",
                    "Matching hexes score +3 only the first time you enter them each turn.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::GoalSwap,
            "Void Goal Swap",
            "Void Swap",
            "Replacement draw when optionally swapping your Goal after hitting a Void edge.",
            None,
            vec![
                opt(
                    "blind-top",
                    "Blind Top",
                    "Top card",
                    "Replace your Goal blindly with the top card of the draw pile.",
                    true,
                ),
                opt(
                    "draw2-pick1",
                    "Draw 2, Pick 1",
                    "2→1 (disc)",
                    "Draw 2 cards, pick 1 as your new Goal, and discard the other.",
                    true,
                ),
                opt(
                    "draw1-pick-hand",
                    "Draw 1, Pick Hand",
                    "1→hand",
                    "Draw 1 card into hand, then set any hand card as your new Goal.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::SanctuarySlot,
            "Sanctuary Slot",
            "Sanctuary",
            "Selects which single power (if any) becomes Sanctuary.",
            None,
            vec![
                opt(
                    "none",
                    "None",
                    "No slot",
                    "All powers keep their primary effect; no Sanctuary slot.",
                    true,
                ),
                opt(
                    "know-how",
                    "Know-How",
                    "KH→Sanc",
                    "Know-How becomes Sanctuary.",
                    true,
                ),
                opt("luck", "Luck", "Lk→Sanc", "Luck becomes Sanctuary.", true),
                opt(
                    "philosophy",
                    "Philosophy",
                    "Ph→Sanc",
                    "Philosophy becomes Sanctuary.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::SanctuaryMode,
            "Sanctuary Scope",
            "Sanc Scope",
            "Protection scope granted by an active Sanctuary slot.",
            None,
            vec![
                opt_ext(
                    "none",
                    "None",
                    "Inactive",
                    "Used when sanctuary_slot is none.",
                    false,
                    false,
                    vec![],
                ),
                opt_ext(
                    "self-or-perim",
                    "Self or Perimeter",
                    "S | P",
                    "Choose self sabotage immunity or perimeter shield.",
                    true,
                    true,
                    vec!["self-or-perimeter"],
                ),
                opt_ext(
                    "self-and-perim",
                    "Self & Perimeter",
                    "S + P",
                    "Grant both self immunity and perimeter shield.",
                    true,
                    true,
                    vec!["self-and-perimeter"],
                ),
                opt(
                    "card-only",
                    "Card Only",
                    "1 Card",
                    "Shield one unshielded placed board card (tile only).",
                    false,
                ),
                opt(
                    "self-or-card",
                    "Self or Card",
                    "S | C",
                    "Choose self immunity or shielding one unshielded board card.",
                    false,
                ),
                opt(
                    "self-and-card",
                    "Self & Card",
                    "S + C",
                    "Grant self immunity and shield one unshielded board card.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::Luck,
            "Luck Variant",
            "Luck",
            "Hand-refresh behavior when Luck is not holding Sanctuary.",
            Some(Power::Luck),
            vec![
                opt(
                    "draw3-keep3",
                    "Draw 3, Keep 3",
                    "D3K3",
                    "Draw 3 cards and keep 3 total.",
                    true,
                ),
                opt(
                    "draw2-keep3",
                    "Draw 2, Keep 3",
                    "D2K3",
                    "Draw 2 cards and keep 3 total.",
                    true,
                ),
                opt(
                    "replace-hand",
                    "Replace Hand",
                    "Discard+3",
                    "Discard your hand and draw a fresh hand.",
                    true,
                ),
                opt_ext(
                    "sanctuary",
                    "Sanctuary",
                    "Slot=Lk",
                    "Sentinel when sanctuary_slot is luck.",
                    false,
                    false,
                    vec![],
                ),
            ],
        ),
        axis_spec(
            AxisId::Philosophy,
            "Philosophy Variant",
            "Philosophy",
            "Goal-swap effect when Philosophy is not holding Sanctuary.",
            Some(Power::Philosophy),
            vec![
                opt(
                    "discard-blind-top",
                    "Discard, Blind Top",
                    "Blind",
                    "Discard your Goal and draw the top card blindly.",
                    true,
                ),
                opt(
                    "discard-draw2-pick1",
                    "Discard, Draw 2 Pick 1",
                    "2→1 (disc)",
                    "Discard Goal, draw 2, keep 1 as Goal, discard the other.",
                    false,
                ),
                opt(
                    "discard-draw1-hand",
                    "Discard, Draw 1 Hand",
                    "1→hand",
                    "Discard Goal, draw 1 into hand, pick a new Goal from hand.",
                    false,
                ),
                opt(
                    "keep-goal-hand",
                    "Keep Goal in Hand",
                    "Swap hand",
                    "Take your old Goal into hand and choose a different hand card.",
                    false,
                ),
                opt_ext(
                    "sanctuary",
                    "Sanctuary",
                    "Slot=Ph",
                    "Sentinel when sanctuary_slot is philosophy.",
                    false,
                    false,
                    vec![],
                ),
            ],
        ),
        axis_spec(
            AxisId::Command,
            "Command Variant",
            "Command",
            "Step budget and hijack scoring for the Command power.",
            Some(Power::Command),
            vec![
                opt(
                    "canon5",
                    "Canonical 5",
                    "5 steps",
                    "Move an opponent up to 5 steps with normal scoring.",
                    true,
                ),
                opt(
                    "canon3",
                    "Canonical 3",
                    "3 steps",
                    "Move an opponent up to 3 steps with normal scoring.",
                    true,
                ),
                opt(
                    "hijack3",
                    "Hijack 3",
                    "3+hijack",
                    "Move an opponent up to 3 steps and claim positive score.",
                    true,
                ),
            ],
        ),
        axis_spec(
            AxisId::Stealth,
            "Stealth Variant",
            "Stealth",
            "Shortcut or teleport scope for the Stealth power.",
            Some(Power::Stealth),
            vec![
                opt(
                    "white-only",
                    "Whitespace Only",
                    "White",
                    "Shortcut across adjacent whitespace gaps.",
                    true,
                ),
                opt(
                    "white-or-same-card",
                    "White or Same Card",
                    "White/Card",
                    "Whitespace shortcut if available, else jump on same card.",
                    false,
                ),
                opt(
                    "same-card-only",
                    "Same Card Only",
                    "Same card",
                    "Teleport to another space on your current card.",
                    false,
                ),
                opt(
                    "local-teleport",
                    "Local Teleport",
                    "Card+adj",
                    "Teleport within your card or any adjacent card.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::Charm,
            "Charm Variant",
            "Charm",
            "Opponent-disruption behavior for the Charm power.",
            Some(Power::Charm),
            vec![
                opt(
                    "flip-only",
                    "Flip Only",
                    "Flip",
                    "Flip an opponent's explorer direction.",
                    true,
                ),
                opt(
                    "peek-and-swap",
                    "Peek & Swap",
                    "Peek+swap",
                    "Inspect opponent's hand and optionally swap 1 card (replaces flip).",
                    false,
                ),
                opt(
                    "flip-and-peek",
                    "Flip & Peek",
                    "Flip+peek",
                    "Flip opponent's direction and inspect their hand.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::Chapters,
            "Chapters Milestones",
            "Chapters",
            "One-way proportional Goal pivots across the score track.",
            None,
            vec![
                opt(
                    "off",
                    "Off",
                    "No pivots",
                    "No automatic milestone pivots.",
                    true,
                ),
                opt(
                    "midlife-50",
                    "Midlife (50%)",
                    "50%",
                    "One Goal pivot at 50% of target.",
                    false,
                ),
                opt(
                    "late-twist-66",
                    "Late Twist (66%)",
                    "66%",
                    "One Goal pivot at 66% of target.",
                    false,
                ),
                opt(
                    "three-act-33-66",
                    "Three-Act (33% & 66%)",
                    "33/66%",
                    "Two symmetric Goal pivots at 33% and 66% of target.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::SideHustle,
            "Side Hustle",
            "Side Hustle",
            "Optional free follow-up granting the played card's other power.",
            None,
            vec![
                opt(
                    "off",
                    "Off",
                    "Single power",
                    "Cards trigger only one power.",
                    true,
                ),
                opt(
                    "luck-only",
                    "Luck Only",
                    "+Luck",
                    "Luck also allows triggering the card's other power.",
                    false,
                ),
                opt(
                    "know-how-only",
                    "Know-How Only",
                    "+KH",
                    "Know-How also allows triggering the card's other power.",
                    false,
                ),
                opt(
                    "greed-only",
                    "Greed Only",
                    "+Greed",
                    "Greed also allows triggering the card's other power after bonus.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::GreedReinvention,
            "Greed Reinvention",
            "Greed Swap",
            "Allows a Greed bonus play to swap a hand card directly into your Goal.",
            Some(Power::Greed),
            vec![
                opt_ext(
                    "off",
                    "Off",
                    "No swap",
                    "Greed bonus plays strictly onto the board.",
                    true,
                    true,
                    vec!["false"],
                ),
                opt_ext(
                    "on",
                    "On",
                    "Goal swap",
                    "Greed bonus may swap a hand card into your Goal.",
                    true,
                    true,
                    vec!["true"],
                ),
            ],
        ),
    ];

    AxisCatalog {
        groups: canonical_axis_groups(),
        axes,
    }
}
