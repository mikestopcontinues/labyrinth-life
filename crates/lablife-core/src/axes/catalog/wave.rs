use super::{axis_spec, opt};
use crate::axes::{AxisId, AxisSpec};
use crate::power::Power;

/// Wave-A & Wave-B mechanics axes (Chapters, Side Hustle, Greed Reinvention, Last Lap,
/// Mid-Stride, Open Market, Creativity, Faith, and 2P Twin Explorers).
pub(super) fn axes() -> Vec<AxisSpec> {
    vec![
        axis_spec(
            AxisId::MidStride,
            "Mid-stride play",
            "Mid-stride",
            "Pause once at any step 0..=5 of your move to play a card and power, then resume walking.",
            "off",
            None,
            vec![
                {
                    let mut o = opt(
                        "off",
                        "Full phase",
                        "finish move before playing card",
                        "Complete Move and Play as separate turn phases.",
                        true,
                    );
                    o.aliases = vec!["false"];
                    o
                },
                {
                    let mut o = opt(
                        "on",
                        "Mid-Stride Play",
                        "play card & power mid-move",
                        "Pause mid-move at any step 0..=5 to play your card.",
                        true,
                    );
                    o.aliases = vec!["true"];
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::TwoPlayerMode,
            "2P mode",
            "2P mode",
            "Standard 1-explorer 2P vs. Twin Explorers (2 explorers per player on 4 interleaved seats).",
            "standard",
            None,
            vec![
                opt(
                    "standard",
                    "Standard 2P",
                    "1 pawn per player",
                    "1 explorer per player.",
                    true,
                ),
                opt(
                    "twin-explorers-min",
                    "Twin Explorers (Min)",
                    "2 pawns · min score",
                    "2 explorers per player; win when both reach target.",
                    false,
                ),
                opt(
                    "twin-explorers-sum",
                    "Twin Explorers (Sum)",
                    "2 pawns · sum score",
                    "2 explorers per player; win on combined team score.",
                    true,
                ),
            ],
        ),
        axis_spec(
            AxisId::Market,
            "Open market",
            "Market",
            "Face-up replacement market with Zero-Click Conveyor auto-flush.",
            "blind-deck",
            None,
            vec![
                opt(
                    "blind-deck",
                    "Blind deck",
                    "draw top card blindly",
                    "Draw replacement card blindly from top of deck.",
                    true,
                ),
                {
                    let mut o = opt(
                        "open-2",
                        "Open Market (2)",
                        "2 face-up draft cards",
                        "Draft from 2 face-up cards or blind deck top.",
                        true,
                    );
                    o.aliases = vec!["open2"];
                    o
                },
                {
                    let mut o = opt(
                        "open-3",
                        "Open Market (3)",
                        "3 face-up draft cards",
                        "Draft from 3 face-up cards or blind deck top.",
                        true,
                    );
                    o.aliases = vec!["open3"];
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::SideHustle,
            "Side hustle",
            "Side hustle",
            "Grant the played card's other power as a free follow-up for one designated power.",
            "off",
            None,
            vec![
                opt(
                    "off",
                    "Off",
                    "at most one power per played card",
                    "Every card grants at most one power.",
                    true,
                ),
                {
                    let mut o = opt(
                        "luck-only",
                        "Luck follow-up",
                        "Luck also unlocks paired power",
                        "Using Luck also unlocks the card's paired power.",
                        true,
                    );
                    o.power_swatch = Some(Power::Luck);
                    o
                },
                {
                    let mut o = opt(
                        "know-how-only",
                        "Know-How follow-up",
                        "Know-How also unlocks paired power",
                        "Using Know-How also unlocks the card's paired power.",
                        true,
                    );
                    o.power_swatch = Some(Power::KnowHow);
                    o
                },
                {
                    let mut o = opt(
                        "greed-only",
                        "Greed follow-up",
                        "Greed also unlocks paired power",
                        "Using Greed also unlocks the card's paired power.",
                        true,
                    );
                    o.power_swatch = Some(Power::Greed);
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::GreedReinvention,
            "Greed reinvention",
            "Greed+",
            "Allow Greed's bonus play to swap a hand card directly into your Goal.",
            "off",
            Some(Power::Greed),
            vec![
                {
                    let mut o = opt(
                        "off",
                        "Standard Greed",
                        "bonus card play onto maze only",
                        "Greed bonus play must place a maze card.",
                        true,
                    );
                    o.power_swatch = Some(Power::Greed);
                    o.aliases = vec!["false"];
                    o
                },
                {
                    let mut o = opt(
                        "on",
                        "Greed Reinvention",
                        "bonus play may swap a hand card into Goal",
                        "Greed bonus play may swap a hand card into your Goal.",
                        true,
                    );
                    o.power_swatch = Some(Power::Greed);
                    o.aliases = vec!["true"];
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::Creativity,
            "Creativity source",
            "Creativity",
            "Whether Creativity can swap a hand card with the Open Market as well as the board.",
            "board-only",
            Some(Power::Creativity),
            vec![
                {
                    let mut o = opt(
                        "board-only",
                        "Board only",
                        "swap hand card with board card",
                        "Swap a hand card with an uninhabited board card.",
                        true,
                    );
                    o.power_swatch = Some(Power::Creativity);
                    o
                },
                {
                    let mut o = opt(
                        "board-or-market",
                        "Board or Market",
                        "swap hand card with board or Open Market",
                        "Swap a hand card with a board card or Open Market card.",
                        false,
                    );
                    o.power_swatch = Some(Power::Creativity);
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::Faith,
            "Faith fallback",
            "Faith",
            "Whether Faith can fall back to another player's Goal when your own Goal has no live power.",
            "own-goal-only",
            Some(Power::Faith),
            vec![
                {
                    let mut o = opt(
                        "own-goal-only",
                        "Own goal only",
                        "channel power from your own Goal card",
                        "Channel a power from your own Goal card.",
                        true,
                    );
                    o.power_swatch = Some(Power::Faith);
                    o
                },
                {
                    let mut o = opt(
                        "table-goal-fallback",
                        "Table fallback",
                        "fallback to another player’s Goal if yours cannot fire",
                        "Fall back to any live table Goal if your own Goal cannot fire.",
                        false,
                    );
                    o.power_swatch = Some(Power::Faith);
                    o
                },
            ],
        ),
        axis_spec(
            AxisId::Chapters,
            "Chapters of life",
            "Chapters",
            "Proportional one-way milestone Goal pivots across the score race.",
            "off",
            None,
            vec![
                opt(
                    "off",
                    "No chapters",
                    "single goal all game",
                    "No milestone Goal pivots.",
                    true,
                ),
                opt(
                    "midlife-50",
                    "Midlife (50%)",
                    "1 goal twist at 50% of target",
                    "One Goal pivot at 50% of target score.",
                    true,
                ),
                opt(
                    "late-twist-66",
                    "Late twist (66%)",
                    "1 goal twist at 66% of target",
                    "One Goal pivot at 66% of target score.",
                    false,
                ),
                opt(
                    "three-act-33-66",
                    "Three Acts (33%/66%)",
                    "2 goal twists at 33% and 66%",
                    "Two Goal pivots at 33% and 66% of target.",
                    true,
                ),
            ],
        ),
        axis_spec(
            AxisId::LastLap,
            "Last lap finale",
            "Last lap",
            "Reverse explorer setup order plus equal-turns final round with earliest-seat tiebreak.",
            "off",
            None,
            vec![
                {
                    let mut o = opt(
                        "off",
                        "Sudden win",
                        "game ends immediately at target",
                        "First player to reach target points wins immediately.",
                        true,
                    );
                    o.aliases = vec!["false"];
                    o
                },
                {
                    let mut o = opt(
                        "on",
                        "Last Lap Finale",
                        "finish equal turns in final round",
                        "Finish the round so all seats take equal turns.",
                        true,
                    );
                    o.aliases = vec!["true", "earliest-tie"];
                    o
                },
            ],
        ),
    ]
}
