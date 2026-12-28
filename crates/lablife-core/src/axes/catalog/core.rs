use super::{axis_spec, opt};
use crate::axes::{AxisId, AxisSpec};

/// Core board, turn-structure, hazard, void, and deck-exhaustion axes.
pub(super) fn axes() -> Vec<AxisSpec> {
    vec![
        axis_spec(
            AxisId::Board,
            "Board",
            "Board",
            "Open tabletop expansion vs. 37-hex bounded Play Mat with rim loops.",
            "open",
            None,
            vec![
                {
                    let mut o = opt(
                        "open",
                        "Open table",
                        "unbounded hex grid",
                        "Unbounded tabletop expansion.",
                        true,
                    );
                    o.compact_label = Some("Open");
                    o
                },
                {
                    let mut o = opt(
                        "pm18",
                        "Play Mat · 18 loops",
                        "37 hexes · 18 rim U-turns",
                        "37-hex mat with 18 smooth rim loops.",
                        true,
                    );
                    o.compact_label = Some("PM18");
                    o
                },
                {
                    let mut o = opt(
                        "pm9",
                        "Play Mat · 9 loops",
                        "37 hexes · 9 alternating U-turns",
                        "37-hex mat with 9 alternating rim loops.",
                        true,
                    );
                    o.compact_label = Some("PM9");
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::TurnOrder,
            "Turn order",
            "Turn",
            "Order of moving your explorer and playing a card each turn.",
            "choice",
            None,
            vec![
                {
                    let mut o = opt(
                        "choice",
                        "Choice",
                        "pick phase order each turn",
                        "Pick Move-then-Play or Play-then-Move every turn.",
                        true,
                    );
                    o.aliases = vec!["choice-per-turn"];
                    o
                },
                {
                    let mut o = opt(
                        "move-first",
                        "Move → Play → Power",
                        "fixed sequence",
                        "Move your explorer first, then play a card.",
                        false,
                    );
                    o.aliases = vec!["move-then-play"];
                    o
                },
                {
                    let mut o = opt(
                        "play-then-move",
                        "Play → Power → Move",
                        "fixed sequence",
                        "Play a card and power before moving.",
                        false,
                    );
                    o.aliases = vec!["play-first"];
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::PowerUse,
            "Power activation",
            "Power",
            "Whether using a power on a played card is mandatory or optional.",
            "mandatory",
            None,
            vec![
                opt(
                    "mandatory",
                    "Mandatory power",
                    "must activate when legal",
                    "Must choose one of the played card's two powers.",
                    true,
                ),
                opt(
                    "optional",
                    "Optional power",
                    "may skip activation",
                    "May decline both powers on a played card.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::FreshHex,
            "Fresh-hex scoring",
            "Fresh hex",
            "Whether re-entering the same card in one turn can score again.",
            "off",
            None,
            vec![
                opt(
                    "off",
                    "Re-score hexes",
                    "hexes may re-score",
                    "Every card entry during movement scores normally.",
                    true,
                ),
                opt(
                    "once-per-turn",
                    "Once / turn",
                    "max 1 score per hex/turn",
                    "Each card scores positive points at most once/turn.",
                    false,
                ),
                {
                    let mut o = opt(
                        "exclude-turn-start",
                        "Exclude start",
                        "starting hex cannot score",
                        "Once per hex/turn, excluding starting hex.",
                        false,
                    );
                    o.aliases = vec!["exclude-start"];
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::Hazards,
            "Hazard penalties",
            "Hazards",
            "Match, mismatch, dead-end, and void point values.",
            "physical-only",
            None,
            vec![
                {
                    let mut o = opt(
                        "physical-only",
                        "Walls & Void",
                        "0 / −1 / −1",
                        "Physical zero-mismatch scoring (0 mismatch, −1 dead-end wall, −1 void).",
                        true,
                    );
                    o.vector = Some("0 / −1 / −1");
                    o.compact_label = Some("0 / −1 / −1");
                    o.aliases = vec!["phys0"];
                    o
                },
                {
                    let mut o = opt(
                        "canonical",
                        "Mismatch & Walls",
                        "−1 / −1 / 0",
                        "Classic hazard penalties (−1 mismatch, −1 dead-end wall, 0 void).",
                        false,
                    );
                    o.vector = Some("−1 / −1 / 0");
                    o.compact_label = Some("−1 / −1 / 0");
                    o.aliases = vec!["canon"];
                    o
                },
                {
                    let mut o = opt(
                        "mismatch-only",
                        "Mismatch",
                        "−1 / 0 / 0",
                        "Only non-matching cards penalize (−1 mismatch, 0 wall, 0 void).",
                        false,
                    );
                    o.vector = Some("−1 / 0 / 0");
                    o.compact_label = Some("−1 / 0 / 0");
                    o
                },
                {
                    let mut o = opt(
                        "all-three",
                        "Mismatch, Walls, & Void",
                        "−1 / −1 / −1",
                        "All three hazards penalize (−1 mismatch, −1 wall, −1 void).",
                        false,
                    );
                    o.vector = Some("−1 / −1 / −1");
                    o.compact_label = Some("−1 / −1 / −1");
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::HazardMove,
            "Hazard movement",
            "Movement",
            "How movement behaves when hitting a dead-end wall or open void.",
            "stop",
            None,
            vec![
                {
                    let mut o = opt(
                        "stop",
                        "Stop",
                        "Stop / Stop",
                        "Reorient and end remaining steps immediately.",
                        true,
                    );
                    o.vector = Some("Stop / Stop");
                    o.compact_label = Some("Stop / Stop");
                    o.aliases = vec!["stop-on-hazard"];
                    o
                },
                {
                    let mut o = opt(
                        "ricochet-walls-stop-void",
                        "Bounce Walls",
                        "Bounce / Stop",
                        "Ricochet off walls, stop on voids.",
                        true,
                    );
                    o.vector = Some("Bounce / Stop");
                    o.compact_label = Some("Bounce / Stop");
                    o.aliases = vec!["ricochet-wall"];
                    o
                },
                {
                    let mut o = opt(
                        "ricochet",
                        "Bounce Both",
                        "Bounce / Bounce",
                        "Bounce back and continue spending remaining steps.",
                        true,
                    );
                    o.vector = Some("Bounce / Bounce");
                    o.compact_label = Some("Bounce / Bounce");
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::VoidRule,
            "Void goal rule",
            "Void",
            "What happens to your Goal card when stepping into the Void.",
            "optional-swap",
            None,
            vec![
                opt(
                    "optional-swap",
                    "Optional swap",
                    "may cycle goal in Void",
                    "Choose whether to keep or swap your Goal.",
                    true,
                ),
                {
                    let mut o = opt(
                        "auto-replace",
                        "Auto-replace",
                        "always draw a new goal",
                        "Always discard and replace your Goal.",
                        true,
                    );
                    o.aliases = vec!["replace-goal"];
                    o
                },
                {
                    let mut o = opt(
                        "keep-goal",
                        "Always keep goal",
                        "never change goal in Void",
                        "Reorient without changing your Goal.",
                        false,
                    );
                    o.in_sweep = false;
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::GoalSwap,
            "Void goal swap",
            "Goal swap",
            "How a replacement Goal card is selected when swapping.",
            "blind-top",
            None,
            vec![
                opt(
                    "blind-top",
                    "Blind top (1)",
                    "draw top goal blindly",
                    "Draw the top deck card as your new Goal.",
                    true,
                ),
                opt(
                    "draw2-pick1",
                    "Draw 2, pick 1",
                    "peek 2 goals, keep 1",
                    "Reveal 2 cards, keep 1 as Goal, discard the other.",
                    false,
                ),
                opt(
                    "crossroads3",
                    "Crossroads (3)",
                    "choose 1 of 3 goals (blind deck only)",
                    "Draft from a shared 3-card face-up display.",
                    false,
                ),
            ],
        ),
        axis_spec(
            AxisId::DeckExhaustion,
            "Empty deck",
            "Empty deck",
            "What happens when the draw pile runs empty.",
            "reshuffle",
            None,
            vec![
                {
                    let mut o = opt(
                        "reshuffle",
                        "Reshuffle",
                        "shuffle discard into deck",
                        "Reshuffle discard pile first, then enter Sudden Death if both empty.",
                        true,
                    );
                    o.aliases = vec!["reshuffle-sd", "reshuffle-then-sudden-death"];
                    o
                },
                {
                    let mut o = opt(
                        "reshuffle-discard",
                        "Reshuffle discard (draw)",
                        "reshuffle discard; tie if all empty",
                        "Reshuffle discard pile; end in a draw if deck, discard, and hands all empty.",
                        false,
                    );
                    o.in_sweep = false;
                    o
                },
                opt(
                    "no-reshuffle-sd",
                    "Sudden Death",
                    "empty deck triggers endgame",
                    "No reshuffle; empty deck starts Sudden Death immediately.",
                    false,
                ),
                {
                    let mut o = opt(
                        "sudden-death-only",
                        "Immediate Sudden Death",
                        "empty deck starts Sudden Death",
                        "Discards stay out; enter Sudden Death immediately when draw pile empties.",
                        false,
                    );
                    o.in_sweep = false;
                    o
                },
                {
                    let mut o = opt(
                        "no-reshuffle-draw",
                        "No reshuffle (draw)",
                        "play remaining hands then draw",
                        "Discards stay out; play remaining hands and end in a tie when empty.",
                        false,
                    );
                    o.in_sweep = false;
                    o
                },
            ],
        ),
    ]
}
