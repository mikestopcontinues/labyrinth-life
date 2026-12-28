use super::{axis_spec, opt};
use crate::axes::{AxisId, AxisSpec};
use crate::power::Power;

/// Power-rework axes (Luck, Command, Sanctuary slot/scope, Know-How override).
pub(super) fn axes() -> Vec<AxisSpec> {
    vec![
        axis_spec(
            AxisId::Luck,
            "Luck",
            "Luck",
            "Card-cycling behavior of Luck (when not assigned Sanctuary).",
            "draw3-keep3",
            Some(Power::Luck),
            vec![
                {
                    let mut o = opt(
                        "draw3-keep3",
                        "Draw 3, keep 3",
                        "draw 3, trim to 3",
                        "Draw 3 cards then trim hand down to 3.",
                        true,
                    );
                    o.power_swatch = Some(Power::Luck);
                    o
                },
                {
                    let mut o = opt(
                        "draw2-keep3",
                        "Draw 2, keep 3",
                        "draw 2, trim to 3",
                        "Draw 2 cards then trim hand down to 3.",
                        true,
                    );
                    o.power_swatch = Some(Power::Luck);
                    o
                },
                {
                    let mut o = opt(
                        "replace-hand",
                        "Replace hand",
                        "discard hand, draw 3",
                        "Discard entire hand and draw 3 fresh cards.",
                        true,
                    );
                    o.power_swatch = Some(Power::Luck);
                    o.aliases = vec!["discard-draw", "discard-and-draw"];
                    o
                },
                {
                    let mut o = opt(
                        "top-deck-power",
                        "Top-deck power",
                        "flip top card, use either power",
                        "Reveal top deck card and use either of its powers.",
                        false,
                    );
                    o.power_swatch = Some(Power::Luck);
                    o
                },
                {
                    let mut o = opt(
                        "sanctuary",
                        "Sanctuary",
                        "Luck becomes Sanctuary",
                        "Luck becomes the Sanctuary protection power.",
                        false,
                    );
                    o.power_swatch = Some(Power::Luck);
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::Command,
            "Command",
            "Command",
            "Who picks forks and scores points during Command movement.",
            "canon5",
            Some(Power::Command),
            vec![
                {
                    let mut o = opt(
                        "canon5",
                        "Canonical (5)",
                        "target scores & hazards apply · 5 steps",
                        "Move target 5 steps; target scores matches and suffers hazards normally.",
                        true,
                    );
                    o.power_swatch = Some(Power::Command);
                    o.aliases = vec!["canonical"];
                    o
                },
                {
                    let mut o = opt(
                        "pos5",
                        "Positional (5)",
                        "target scores matches; penalties waived · 5 steps",
                        "Move target 5 steps; target still scores Goal matches, while negative score deltas (mismatches, walls, and voids) are waived.",
                        true,
                    );
                    o.power_swatch = Some(Power::Command);
                    o
                },
                {
                    let mut o = opt(
                        "canon3",
                        "Canonical (3)",
                        "target scores & hazards apply · 3 steps",
                        "Move target 3 steps; target scores matches and suffers hazards normally.",
                        false,
                    );
                    o.power_swatch = Some(Power::Command);
                    o
                },
                {
                    let mut o = opt(
                        "pos3",
                        "Positional (3)",
                        "target scores matches; penalties waived · 3 steps",
                        "Move target 3 steps; target still scores Goal matches, while negative score deltas (mismatches, walls, and voids) are waived.",
                        false,
                    );
                    o.power_swatch = Some(Power::Command);
                    o.aliases = vec!["positional-3"];
                    o
                },
                {
                    let mut o = opt(
                        "hijack3",
                        "Hijack (3)",
                        "move opponent 3 · caster claims matches",
                        "Caster moves target 3 steps and claims matches against the caster's Goal.",
                        true,
                    );
                    o.power_swatch = Some(Power::Command);
                    o.aliases = vec!["hijack-3"];
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::SanctuarySlot,
            "Sanctuary",
            "Sanctuary",
            "Which power (if any) serves as Sanctuary protection.",
            "deviance",
            None,
            vec![
                opt(
                    "none",
                    "No Sanctuary",
                    "keep all 16 base powers",
                    "All printed sabotage powers remain active.",
                    true,
                ),
                {
                    let mut o = opt(
                        "know-how",
                        "Know-How",
                        "swap out Know-How",
                        "Know-How protects; Deviance swaps cards.",
                        true,
                    );
                    o.power_swatch = Some(Power::KnowHow);
                    o
                },
                {
                    let mut o = opt(
                        "luck",
                        "Luck",
                        "swap out Luck (clears TrimHand)",
                        "Luck protects; Deviance swaps & Know-How removes.",
                        true,
                    );
                    o.power_swatch = Some(Power::Luck);
                    o
                },
                {
                    let mut o = opt(
                        "deviance",
                        "Deviance",
                        "swap out Deviance",
                        "Deviance protects; Know-How removes cards.",
                        true,
                    );
                    o.power_swatch = Some(Power::Deviance);
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::SanctuaryMode,
            "Sanctuary scope",
            "Scope",
            "What Sanctuary protects until your next turn.",
            "perim-inhab",
            None,
            vec![
                {
                    let mut o = opt(
                        "none",
                        "Off",
                        "no Sanctuary active",
                        "Sanctuary is inactive because no power slot holds Sanctuary.",
                        false,
                    );
                    o.in_sweep = false;
                    o
                },
                opt(
                    "self-only",
                    "Self",
                    "explorer immune to Charm/Command",
                    "Protects your explorer from sabotage.",
                    true,
                ),
                {
                    let mut o = opt(
                        "perim-only",
                        "Ring",
                        "7-card perimeter shield",
                        "Protects the 7-card perimeter around your explorer.",
                        true,
                    );
                    o.aliases = vec!["perimeter-only"];
                    o
                },
                {
                    let mut o = opt(
                        "self-and-perim",
                        "Self & Ring",
                        "explorer + 7-card perimeter",
                        "Protects both your explorer and the 7-card perimeter.",
                        true,
                    );
                    o.aliases = vec!["self-and-perimeter"];
                    o
                },
                {
                    let mut o = opt(
                        "perim-inhab",
                        "Ring & Pawns",
                        "7-card perimeter & explorers on it",
                        "Protects 7-card ring and explorers on it.",
                        true,
                    );
                    o.aliases = vec!["perimeter-and-inhabitants"];
                    o
                },
                {
                    let mut o = opt(
                        "self-or-perim",
                        "Self or Ring",
                        "pick explorer or 7-card ring",
                        "Choose explorer immunity or 7-card perimeter shield.",
                        false,
                    );
                    o.aliases = vec!["self-or-perimeter"];
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::KnowHowOverride,
            "Know-How",
            "Know-How",
            "Card removal behavior of Know-How when not Sanctuary.",
            "remove-only",
            Some(Power::KnowHow),
            vec![
                {
                    let mut o = opt(
                        "default",
                        "Standard",
                        "slot-dependent default",
                        "Uses slot default (Remove + Draw under Deviance Sanctuary, Remove Only otherwise).",
                        false,
                    );
                    o.in_sweep = false;
                    o
                },
                {
                    let mut o = opt(
                        "remove-only",
                        "Remove only",
                        "remove a tile, no draw",
                        "Discard one uninhabited maze card.",
                        true,
                    );
                    o.power_swatch = Some(Power::KnowHow);
                    o
                },
                {
                    let mut o = opt(
                        "remove-and-draw",
                        "Remove & draw",
                        "remove a tile and draw 1",
                        "Discard one uninhabited card and draw a card.",
                        true,
                    );
                    o.power_swatch = Some(Power::KnowHow);
                    o
                },
            ],
        ),
    ]
}
