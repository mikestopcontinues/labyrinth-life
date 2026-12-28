use super::{RulesetFieldSpec, bool_field, number_field, opt, select_field};
use crate::axes::AxisGroup;

/// Core turn, movement/hazard, scoring/endgame, and playmat `RulesetConfig` fields (18 fields).
pub(super) fn fields() -> Vec<RulesetFieldSpec> {
    vec![
        select_field(
            "turnOrderMode",
            AxisGroup::TurnSetup,
            "Turn order",
            "Order of moving your explorer and playing a card each turn.",
            vec![
                opt(
                    "choice-per-turn",
                    "Choice each turn",
                    "Pick Move-then-Play or Play-then-Move at the start of every turn.",
                ),
                opt(
                    "move-then-play",
                    "Move then Play",
                    "Move your explorer first, then place a card and use a power.",
                ),
                opt(
                    "play-then-move",
                    "Play then Move",
                    "Place a card and resolve its power before moving your explorer.",
                ),
            ],
        ),
        number_field(
            "initialHandSize",
            AxisGroup::TurnSetup,
            "Opening hand size",
            "Cards dealt during setup (1 becomes your Goal, 1 your starting tile).",
            3,
            7,
            Some("cards"),
        ),
        select_field(
            "hazardMoveMode",
            AxisGroup::MovementHazards,
            "Hazard movement",
            "How movement behaves when hitting a dead-end wall or open void.",
            vec![
                opt(
                    "stop-on-hazard",
                    "Stop on hazard",
                    "Reorient and end remaining steps immediately on walls and voids.",
                ),
                opt(
                    "ricochet",
                    "Ricochet off hazards",
                    "Bounce back and continue spending remaining steps after walls and voids.",
                ),
                opt(
                    "ricochet-walls-stop-void",
                    "Bounce walls, stop on void",
                    "Ricochet off dead-end walls but stop immediately when entering a void.",
                ),
            ],
        ),
        select_field(
            "voidBehavior",
            AxisGroup::MovementHazards,
            "Void goal rule",
            "What happens to your Goal card when your explorer steps into the Void.",
            vec![
                opt(
                    "optional-swap",
                    "Optional goal swap",
                    "Choose whether to keep your current Goal or swap for a new one.",
                ),
                opt(
                    "replace-goal",
                    "Forced goal swap",
                    "Always discard your Goal and draw a replacement from the deck.",
                ),
                opt(
                    "keep-goal",
                    "Always keep goal",
                    "Reorient without changing your Goal card.",
                ),
            ],
        ),
        select_field(
            "goalSwapMode",
            AxisGroup::MovementHazards,
            "Void goal draw",
            "How a replacement Goal card is selected when swapping at a Void.",
            vec![
                opt(
                    "blind-top",
                    "Blind top card",
                    "Draw the top card of the deck as your new Goal.",
                ),
                opt(
                    "draw2-pick1",
                    "Draw 2, pick 1",
                    "Reveal 2 cards from the deck, keep 1 as your new Goal, discard the other.",
                ),
                opt(
                    "crossroads3",
                    "Crossroads (pick 1 of 3)",
                    "Choose from a shared 3-card Crossroads display of face-up Goals.",
                ),
            ],
        ),
        select_field(
            "freshHexMode",
            AxisGroup::MovementHazards,
            "Fresh-hex scoring",
            "Controls whether re-entering the same card in one turn can score again.",
            vec![
                opt(
                    "off",
                    "Standard (every entry)",
                    "Every card entry during movement scores normally.",
                ),
                opt(
                    "once-per-turn",
                    "Once per hex per turn",
                    "Each board card can score positive points at most once per turn.",
                ),
                opt(
                    "exclude-turn-start",
                    "Exclude starting hex",
                    "Same as once-per-turn, and your starting hex cannot score this turn.",
                ),
            ],
        ),
        bool_field(
            "reorientMustFlip",
            AxisGroup::MovementHazards,
            "Reorient must flip facing",
            "Curiosity and Charm must reverse facing rather than leaving direction unchanged.",
        ),
        number_field(
            "matchPoints",
            AxisGroup::ScoringEndgame,
            "Goal match points",
            "Points earned when stepping onto a card sharing a power with your Goal.",
            1,
            10,
            Some("pts"),
        ),
        number_field(
            "mismatchPoints",
            AxisGroup::ScoringEndgame,
            "Non-match points",
            "Points (0 or penalty) when entering a card that does not match your Goal.",
            -5,
            0,
            Some("pts"),
        ),
        number_field(
            "deadEndPenalty",
            AxisGroup::ScoringEndgame,
            "Dead-end wall penalty",
            "Points lost when walking into a dead-end wall.",
            -5,
            0,
            Some("pts"),
        ),
        number_field(
            "voidPoints",
            AxisGroup::ScoringEndgame,
            "Void penalty",
            "Points gained or lost when stepping off the maze into the Void.",
            -5,
            5,
            Some("pts"),
        ),
        bool_field(
            "allowNegativeScores",
            AxisGroup::ScoringEndgame,
            "Allow negative scores",
            "Let player scores dip below 0 instead of clamping at a 0 floor.",
        ),
        select_field(
            "overdriveMode",
            AxisGroup::ScoringEndgame,
            "Reshuffle overdrive",
            "Optional endgame acceleration triggered after the first deck reshuffle.",
            vec![
                opt(
                    "none",
                    "Off",
                    "Scoring and targets stay constant across reshuffles.",
                ),
                opt(
                    "bonus-match-point",
                    "+1 match point",
                    "Goal matches award +1 extra point after the first reshuffle.",
                ),
                opt(
                    "lower-target-by-two",
                    "Target −2 points",
                    "Lowers the winning target by 2 points after the first reshuffle.",
                ),
            ],
        ),
        select_field(
            "deckExhaustionMode",
            AxisGroup::ScoringEndgame,
            "Empty deck rule",
            "How the game continues when the draw pile runs out of cards.",
            vec![
                opt(
                    "reshuffle-then-sudden-death",
                    "Reshuffle, then Sudden Death",
                    "Reshuffle discards first; if both piles empty, enter Sudden Death.",
                ),
                opt(
                    "reshuffle-discard",
                    "Reshuffle discard (draw if empty)",
                    "Reshuffle discards; end in a tie if deck, discard, and hands all empty.",
                ),
                opt(
                    "sudden-death-only",
                    "Immediate Sudden Death",
                    "Discards stay out; enter Sudden Death as soon as the draw pile empties.",
                ),
                opt(
                    "no-reshuffle-draw",
                    "No reshuffle (tie on empty)",
                    "Discards stay out; play remaining hands then end in a draw.",
                ),
                opt(
                    "armageddon-only",
                    "Auto Armageddon",
                    "Reclaim all uninhabited board cards and discards into a fresh deck.",
                ),
                opt(
                    "sudden-death-or-armageddon",
                    "Leader chooses (PDF Classic)",
                    "The score leader chooses Sudden Death or Armageddon when the deck empties.",
                ),
            ],
        ),
        select_field(
            "voidOnEmptyDeck",
            AxisGroup::ScoringEndgame,
            "Void when deck is empty",
            "Fallback when a player swaps their Goal at a Void with no draw cards left.",
            vec![
                opt(
                    "keep-goal",
                    "Keep current goal",
                    "Keep your existing Goal card when no replacement can be drawn.",
                ),
                opt(
                    "draw-discard",
                    "Draw from discard",
                    "Take the top card of the discard pile as a new Goal.",
                ),
                opt(
                    "no-goal",
                    "Clear goal",
                    "Play without an active Goal until a card becomes available.",
                ),
            ],
        ),
        select_field(
            "deadlockMode",
            AxisGroup::ScoringEndgame,
            "Sealed-maze deadlock",
            "How to resolve a board where no legal card placement exists.",
            vec![
                opt(
                    "draw-tie",
                    "End in tie",
                    "Immediately end the game in a deadlock draw.",
                ),
                opt(
                    "fallback-place",
                    "Allow fallback placement",
                    "Permit an unconstrained placement to reopen the maze.",
                ),
            ],
        ),
        bool_field(
            "infinitePlaymat",
            AxisGroup::TablePlaymat,
            "37-Hex Play Mat",
            "Play on the bounded 37-hex mat with rim U-turn loops and card replacement.",
        ),
        select_field(
            "playmatRimMode",
            AxisGroup::TablePlaymat,
            "Play Mat rim loops",
            "Perimeter connector loop density around the 37-hex Play Mat.",
            vec![
                opt(
                    "half9-loops",
                    "9 alternating loops (PM9)",
                    "9 rim U-turn loops alternating with 15 open rim voids.",
                ),
                opt(
                    "full18-loops",
                    "18 full loops (PM18)",
                    "18 smooth rim U-turn loops with 6 corner voids.",
                ),
                opt(
                    "six-loops",
                    "6 centered loops",
                    "1 centered rim U-turn loop on each side of the mat.",
                ),
            ],
        ),
    ]
}
