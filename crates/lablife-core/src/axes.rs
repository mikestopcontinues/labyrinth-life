use crate::id::{ConfigKey, INFINITE_PLAYMAT_RADIUS};
use crate::ruleset::{
    ChaptersMode, CommandMode, DeckExhaustionMode, DevianceMode, FreshHexMode, GoalSwapMode,
    HazardMoveMode, KnowHowMode, LuckMode, PlaymatRimMode, RulesetConfig, SanctuaryMode,
    SideHustleMode, TurnOrderMode, VoidBehavior,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Closed set of canonical ruleset competition/tuning axes.
/// Exhaustive ordering (`AxisId::ALL`) guarantees deterministic semantic keys across Rust & TS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum AxisId {
    Board,
    TurnOrder,
    Hazards,
    VoidRule,
    HazardMove,
    Luck,
    SanctuarySlot,
    SanctuaryMode,
    KnowHowOverride,
    Command,
    DeckExhaustion,
    PowerUse,
    FreshHex,
    GoalSwap,
    Chapters,
    SideHustle,
    GreedReinvention,
    LastLap,
    MidStride,
}

impl AxisId {
    pub const ALL: [Self; 19] = [
        Self::Board,
        Self::TurnOrder,
        Self::Hazards,
        Self::VoidRule,
        Self::HazardMove,
        Self::Luck,
        Self::SanctuarySlot,
        Self::SanctuaryMode,
        Self::KnowHowOverride,
        Self::Command,
        Self::DeckExhaustion,
        Self::PowerUse,
        Self::FreshHex,
        Self::GoalSwap,
        Self::Chapters,
        Self::SideHustle,
        Self::GreedReinvention,
        Self::LastLap,
        Self::MidStride,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::TurnOrder => "turn-order",
            Self::Hazards => "hazards",
            Self::VoidRule => "void-rule",
            Self::HazardMove => "hazard-move",
            Self::Luck => "luck",
            Self::SanctuarySlot => "sanctuary-slot",
            Self::SanctuaryMode => "sanctuary-mode",
            Self::KnowHowOverride => "know-how-override",
            Self::Command => "command",
            Self::DeckExhaustion => "deck-exhaustion",
            Self::PowerUse => "power-use",
            Self::FreshHex => "fresh-hex",
            Self::GoalSwap => "goal-swap",
            Self::Chapters => "chapters",
            Self::SideHustle => "side-hustle",
            Self::GreedReinvention => "greed-reinvention",
            Self::LastLap => "last-lap",
            Self::MidStride => "mid-stride",
        }
    }

    pub const fn short_key(self) -> &'static str {
        match self {
            Self::Board => "bd",
            Self::TurnOrder => "to",
            Self::Hazards => "hz",
            Self::VoidRule => "vr",
            Self::HazardMove => "hm",
            Self::Luck => "lk",
            Self::SanctuarySlot => "ss",
            Self::SanctuaryMode => "sm",
            Self::KnowHowOverride => "kh",
            Self::Command => "cm",
            Self::DeckExhaustion => "de",
            Self::PowerUse => "pu",
            Self::FreshHex => "fh",
            Self::GoalSwap => "gs",
            Self::Chapters => "ch",
            Self::SideHustle => "sh",
            Self::GreedReinvention => "gr",
            Self::LastLap => "ll",
            Self::MidStride => "ms",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == s || a.short_key() == s)
    }

    pub const fn group(self) -> AxisGroup {
        match self {
            Self::Board => AxisGroup::TablePlaymat,
            Self::TurnOrder | Self::LastLap | Self::MidStride => AxisGroup::TurnSetup,
            Self::Hazards | Self::DeckExhaustion | Self::Chapters => AxisGroup::ScoringEndgame,
            Self::VoidRule | Self::HazardMove | Self::FreshHex | Self::GoalSwap => {
                AxisGroup::MovementHazards
            }
            Self::Luck
            | Self::SanctuarySlot
            | Self::SanctuaryMode
            | Self::KnowHowOverride
            | Self::Command
            | Self::PowerUse
            | Self::SideHustle
            | Self::GreedReinvention => AxisGroup::Powers,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum AxisGroup {
    TurnSetup,
    MovementHazards,
    Powers,
    ScoringEndgame,
    TablePlaymat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisGroupMeta {
    pub id: AxisGroup,
    pub label: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisOptionSpec {
    pub value: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisSpec {
    pub id: AxisId,
    pub short_key: &'static str,
    pub group: AxisGroup,
    pub label: &'static str,
    pub description: &'static str,
    pub default_value: &'static str,
    pub options: Vec<AxisOptionSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AxisCatalog {
    pub groups: Vec<AxisGroupMeta>,
    pub axes: Vec<AxisSpec>,
}

/// Single canonical catalog of all 19 competition/tuning axes, consumed by `lablife-codegen`
/// (emitting `@lablife/contract/src/generated/axisCatalog.json`) and future `lablife-lab` sweeps.
pub fn canonical_axis_catalog() -> AxisCatalog {
    let opt = |value: &'static str, label: &'static str, description: &'static str| AxisOptionSpec {
        value,
        label,
        description,
    };

    AxisCatalog {
        groups: vec![
            AxisGroupMeta {
                id: AxisGroup::TurnSetup,
                label: "Turn & Setup",
                description: "Turn sequence, opening hand size, mid-stride flow, and endgame cadence.",
            },
            AxisGroupMeta {
                id: AxisGroup::MovementHazards,
                label: "Movement & Hazards",
                description: "Explorer steps, dead-ends, voids, goal swaps, and fresh-hex scoring.",
            },
            AxisGroupMeta {
                id: AxisGroup::Powers,
                label: "Powers",
                description: "Power variants, Sanctuary protection, Side Hustle, and optional power use.",
            },
            AxisGroupMeta {
                id: AxisGroup::ScoringEndgame,
                label: "Scoring & Endgame",
                description: "Match/hazard points, Chapters milestones, and deck exhaustion.",
            },
            AxisGroupMeta {
                id: AxisGroup::TablePlaymat,
                label: "Table & Play Mat",
                description: "Open table vs. 37-hex Play Mat and rim loop layouts.",
            },
        ],
        axes: vec![
            AxisSpec {
                id: AxisId::Board,
                short_key: AxisId::Board.short_key(),
                group: AxisId::Board.group(),
                label: "Board topology",
                description: "Open tabletop expansion vs. 37-hex bounded Play Mat with rim loops.",
                default_value: "open",
                options: vec![
                    opt("open", "Open Table", "Unbounded tabletop expansion."),
                    opt("pm9", "Play Mat (9 loops)", "37-hex mat with 9 alternating rim loops."),
                    opt("pm18", "Play Mat (18 loops)", "37-hex mat with 18 smooth rim loops."),
                ],
            },
            AxisSpec {
                id: AxisId::TurnOrder,
                short_key: AxisId::TurnOrder.short_key(),
                group: AxisId::TurnOrder.group(),
                label: "Turn order",
                description: "Order of moving your explorer and playing a card each turn.",
                default_value: "choice",
                options: vec![
                    opt("choice", "Choice each turn", "Pick Move-then-Play or Play-then-Move every turn."),
                    opt("move-first", "Move then Play", "Move your explorer first, then play a card."),
                    opt("play-first", "Play then Move", "Play a card and power before moving."),
                ],
            },
            AxisSpec {
                id: AxisId::Hazards,
                short_key: AxisId::Hazards.short_key(),
                group: AxisId::Hazards.group(),
                label: "Scoring & hazard points",
                description: "Match, mismatch, dead-end, and void point values.",
                default_value: "phys0",
                options: vec![
                    opt("phys0", "+3 / 0 / -1 / -1", "Physical zero-mismatch scoring (+3 match, -1 wall/void)."),
                    opt("canon", "+2 / -1 / -1 / 0", "Classic +2 match, -1 mismatch, -1 wall, 0 void."),
                ],
            },
            AxisSpec {
                id: AxisId::VoidRule,
                short_key: AxisId::VoidRule.short_key(),
                group: AxisId::VoidRule.group(),
                label: "Void goal rule",
                description: "What happens to your Goal card when stepping into the Void.",
                default_value: "optional-swap",
                options: vec![
                    opt("optional-swap", "Optional goal swap", "Choose whether to keep or swap your Goal."),
                    opt("replace-goal", "Forced goal swap", "Always discard and replace your Goal."),
                    opt("keep-goal", "Always keep goal", "Reorient without changing your Goal."),
                ],
            },
            AxisSpec {
                id: AxisId::HazardMove,
                short_key: AxisId::HazardMove.short_key(),
                group: AxisId::HazardMove.group(),
                label: "Hazard movement",
                description: "How movement behaves when hitting a dead-end wall or open void.",
                default_value: "stop",
                options: vec![
                    opt("stop", "Stop on hazard", "Reorient and end remaining steps immediately."),
                    opt("ricochet", "Ricochet", "Bounce back and continue spending remaining steps."),
                    opt("ricochet-wall", "Bounce walls, stop on void", "Ricochet off walls, stop on voids."),
                ],
            },
            AxisSpec {
                id: AxisId::Luck,
                short_key: AxisId::Luck.short_key(),
                group: AxisId::Luck.group(),
                label: "Luck variant",
                description: "Card-cycling behavior of Luck (when not assigned Sanctuary).",
                default_value: "draw3-keep3",
                options: vec![
                    opt("draw3-keep3", "Draw 3, keep 3", "Draw 3 cards then trim hand down to 3."),
                    opt("draw2-keep3", "Draw 2, keep 3", "Draw 2 cards then trim hand down to 3."),
                    opt("discard-draw", "Replace hand", "Discard entire hand and draw 3 fresh cards."),
                    opt("top-deck-power", "Top-deck power", "Reveal top deck card and use either of its powers."),
                    opt("sanctuary", "Sanctuary", "Luck becomes the Sanctuary protection power."),
                ],
            },
            AxisSpec {
                id: AxisId::SanctuarySlot,
                short_key: AxisId::SanctuarySlot.short_key(),
                group: AxisId::SanctuarySlot.group(),
                label: "Sanctuary power slot",
                description: "Which power (if any) serves as Sanctuary protection.",
                default_value: "deviance",
                options: vec![
                    opt("deviance", "Deviance -> Sanctuary", "Deviance protects; Know-How removes cards."),
                    opt("know-how", "Know-How -> Sanctuary", "Know-How protects; Deviance swaps cards."),
                    opt("luck", "Luck -> Sanctuary", "Luck protects; Deviance swaps & Know-How removes."),
                    opt("none", "No Sanctuary", "All printed sabotage powers remain active."),
                ],
            },
            AxisSpec {
                id: AxisId::SanctuaryMode,
                short_key: AxisId::SanctuaryMode.short_key(),
                group: AxisId::SanctuaryMode.group(),
                label: "Sanctuary scope",
                description: "What Sanctuary protects until your next turn.",
                default_value: "perim-inhab",
                options: vec![
                    opt("perim-inhab", "Ring + inhabitants", "Protects 7-card ring and explorers on it."),
                    opt("perim-only", "Ring only", "Protects the 7-card perimeter around your explorer."),
                    opt("self-or-perim", "Self or ring", "Choose explorer immunity or 7-card perimeter shield."),
                    opt("self-and-perim", "Self and ring", "Protects both your explorer and the 7-card perimeter."),
                    opt("self-only", "Self only", "Protects your explorer from sabotage."),
                ],
            },
            AxisSpec {
                id: AxisId::KnowHowOverride,
                short_key: AxisId::KnowHowOverride.short_key(),
                group: AxisId::KnowHowOverride.group(),
                label: "Know-How action",
                description: "Card removal behavior of Know-How when not Sanctuary.",
                default_value: "remove-only",
                options: vec![
                    opt("remove-only", "Remove only", "Discard one uninhabited maze card."),
                    opt("remove-and-draw", "Remove + draw", "Discard one uninhabited card and draw a card."),
                ],
            },
            AxisSpec {
                id: AxisId::Command,
                short_key: AxisId::Command.short_key(),
                group: AxisId::Command.group(),
                label: "Command rule",
                description: "Who picks forks and scores points during Command movement.",
                default_value: "canonical",
                options: vec![
                    opt("canonical", "Canonical (5 steps)", "Target scores/penalties apply normally."),
                    opt("hijack-3", "Hijack Score (3 steps)", "Caster moves target 3 steps and claims matches."),
                    opt("positional-3", "Positional (3 steps)", "Move target 3 steps with zero score changes."),
                ],
            },
            AxisSpec {
                id: AxisId::DeckExhaustion,
                short_key: AxisId::DeckExhaustion.short_key(),
                group: AxisId::DeckExhaustion.group(),
                label: "Deck exhaustion",
                description: "What happens when the draw pile runs empty.",
                default_value: "reshuffle-sd",
                options: vec![
                    opt("reshuffle-sd", "Reshuffle then SD", "Reshuffle once, then trigger Sudden Death."),
                    opt("no-reshuffle-sd", "Sudden Death only", "No reshuffle; empty deck starts Sudden Death."),
                    opt("reshuffle", "Always reshuffle", "Always reshuffle discard pile into draw pile."),
                ],
            },
            AxisSpec {
                id: AxisId::PowerUse,
                short_key: AxisId::PowerUse.short_key(),
                group: AxisId::PowerUse.group(),
                label: "Power activation",
                description: "Whether using a power on a played card is mandatory or optional.",
                default_value: "mandatory",
                options: vec![
                    opt("mandatory", "Mandatory", "Must choose one of the played card's two powers."),
                    opt("optional", "Optional", "May decline both powers on a played card."),
                ],
            },
            AxisSpec {
                id: AxisId::FreshHex,
                short_key: AxisId::FreshHex.short_key(),
                group: AxisId::FreshHex.group(),
                label: "Fresh-hex scoring",
                description: "Whether re-entering the same card in one turn can score again.",
                default_value: "off",
                options: vec![
                    opt("off", "Every entry", "Every card entry during movement scores normally."),
                    opt("once-per-turn", "Once per hex/turn", "Each card scores positive points at most once/turn."),
                    opt("exclude-start", "Exclude starting hex", "Once per hex/turn, excluding starting hex."),
                ],
            },
            AxisSpec {
                id: AxisId::GoalSwap,
                short_key: AxisId::GoalSwap.short_key(),
                group: AxisId::GoalSwap.group(),
                label: "Void goal draw",
                description: "How a replacement Goal card is selected when swapping.",
                default_value: "blind-top",
                options: vec![
                    opt("blind-top", "Blind top", "Draw the top deck card as your new Goal."),
                    opt("draw2-pick1", "Draw 2, pick 1", "Reveal 2 cards, keep 1 as Goal, discard the other."),
                    opt("crossroads3", "Crossroads (1 of 3)", "Draft from a shared 3-card face-up display."),
                ],
            },
            AxisSpec {
                id: AxisId::Chapters,
                short_key: AxisId::Chapters.short_key(),
                group: AxisId::Chapters.group(),
                label: "Chapters (Goal milestones)",
                description: "Proportional one-way milestone Goal pivots across the score race.",
                default_value: "off",
                options: vec![
                    opt("off", "Off", "No milestone Goal pivots."),
                    opt("midlife-50", "Midlife (50%)", "One Goal pivot at 50% of target score."),
                    opt("late-twist-66", "Late Twist (66%)", "One Goal pivot at 66% of target score."),
                    opt("three-act-33-66", "Three-Act (33% & 66%)", "Two Goal pivots at 33% and 66% of target."),
                ],
            },
            AxisSpec {
                id: AxisId::SideHustle,
                short_key: AxisId::SideHustle.short_key(),
                group: AxisId::SideHustle.group(),
                label: "Side Hustle follow-up",
                description: "Grant the played card's other power as a free follow-up for one designated power.",
                default_value: "off",
                options: vec![
                    opt("off", "Off", "Every card grants at most one power."),
                    opt("luck-only", "Luck follow-up", "Using Luck also unlocks the card's paired power."),
                    opt("know-how-only", "Know-How follow-up", "Using Know-How also unlocks the card's paired power."),
                    opt("greed-only", "Greed follow-up", "Using Greed also unlocks the card's paired power."),
                ],
            },
            AxisSpec {
                id: AxisId::GreedReinvention,
                short_key: AxisId::GreedReinvention.short_key(),
                group: AxisId::GreedReinvention.group(),
                label: "Greed reinvention",
                description: "Allow Greed's bonus play to swap a hand card directly into your Goal.",
                default_value: "off",
                options: vec![
                    opt("off", "Off", "Greed bonus play must place a maze card."),
                    opt("on", "On", "Greed bonus play may swap a hand card into your Goal."),
                ],
            },
            AxisSpec {
                id: AxisId::LastLap,
                short_key: AxisId::LastLap.short_key(),
                group: AxisId::LastLap.group(),
                label: "Last Lap finale",
                description: "Reverse explorer setup order plus equal-turns final round with earliest-seat tiebreak.",
                default_value: "off",
                options: vec![
                    opt("off", "Immediate win", "First player to reach target points wins immediately."),
                    opt("earliest-tie", "Equal turns (earliest-seat tie)", "Finish the round so all seats take equal turns."),
                ],
            },
            AxisSpec {
                id: AxisId::MidStride,
                short_key: AxisId::MidStride.short_key(),
                group: AxisId::MidStride.group(),
                label: "Mid-Stride card play",
                description: "Pause once at any step 0..=5 of your move to play a card and power, then resume walking.",
                default_value: "off",
                options: vec![
                    opt("off", "Discrete phases", "Complete Move and Play as separate turn phases."),
                    opt("on", "Mid-Stride pause", "Pause mid-move at any step 0..=5 to play your card."),
                ],
            },
        ],
    }
}

/// Ordered map of `AxisId -> value` producing deterministic, self-describing `ConfigKey`s
/// with zero positional `|`-index fragility.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxisAssignment {
    pub values: BTreeMap<AxisId, String>,
}

impl AxisAssignment {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, axis: AxisId, value: impl Into<String>) -> &mut Self {
        self.values.insert(axis, value.into());
        self
    }

    pub fn get(&self, axis: AxisId) -> Option<&str> {
        self.values.get(&axis).map(String::as_str)
    }

    /// Deterministic canonical key folded in exact `AxisId::ALL` order (`"bd=open|to=choice|..."`).
    pub fn semantic_key(&self) -> ConfigKey {
        let mut out = String::new();
        for axis in AxisId::ALL {
            if let Some(val) = self.values.get(&axis) {
                if !out.is_empty() {
                    out.push('|');
                }
                let _ = write!(out, "{}={val}", axis.short_key());
            }
        }
        ConfigKey::from(out)
    }

    /// Parses a self-describing `key=value|...` config key produced by `semantic_key()`.
    pub fn parse_semantic_key(key: &str) -> Result<Self, String> {
        let mut out = Self::new();
        if key.trim().is_empty() {
            return Ok(out);
        }
        for part in key.split('|') {
            let Some((k, v)) = part.split_once('=') else {
                return Err(format!("invalid axis segment '{part}' (expected key=value)"));
            };
            let Some(axis) = AxisId::from_id(k) else {
                return Err(format!("unknown axis key '{k}'"));
            };
            out.set(axis, v);
        }
        Ok(out)
    }

    /// Applies all assigned axes onto a `RulesetConfig` cleanly.
    pub fn apply_to_config(&self, cfg: &mut RulesetConfig) -> Result<(), String> {
        for (&axis, val) in &self.values {
            apply_axis_value(cfg, axis, val)?;
        }
        Ok(())
    }
}

pub fn apply_axis_value(cfg: &mut RulesetConfig, axis: AxisId, value: &str) -> Result<(), String> {
    match axis {
        AxisId::Board => match value {
            "open" => {
                cfg.infinite_playmat = false;
                cfg.board_radius_limit = None;
            }
            "pm9" => {
                cfg.infinite_playmat = true;
                cfg.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                cfg.playmat_rim_mode = PlaymatRimMode::Half9Loops;
            }
            "pm18" => {
                cfg.infinite_playmat = true;
                cfg.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                cfg.playmat_rim_mode = PlaymatRimMode::Full18Loops;
            }
            _ => return Err(format!("unknown board value '{value}'")),
        },
        AxisId::TurnOrder => {
            cfg.turn_order_mode = match value {
                "choice" | "choice-per-turn" => TurnOrderMode::ChoicePerTurn,
                "move-first" | "move-then-play" => TurnOrderMode::MoveThenPlay,
                "play-first" | "play-then-move" => TurnOrderMode::PlayThenMove,
                _ => return Err(format!("unknown turn-order value '{value}'")),
            };
        }
        AxisId::Hazards => match value {
            "phys0" => {
                cfg.match_points = 3;
                cfg.mismatch_points = 0;
                cfg.dead_end_penalty = -1;
                cfg.void_points = -1;
            }
            "canon" => {
                cfg.match_points = 2;
                cfg.mismatch_points = -1;
                cfg.dead_end_penalty = -1;
                cfg.void_points = 0;
            }
            _ => return Err(format!("unknown hazards value '{value}'")),
        },
        AxisId::VoidRule => {
            cfg.void_behavior = match value {
                "optional-swap" => VoidBehavior::OptionalSwap,
                "replace-goal" => VoidBehavior::ReplaceGoal,
                "keep-goal" => VoidBehavior::KeepGoal,
                _ => return Err(format!("unknown void-rule value '{value}'")),
            };
        }
        AxisId::HazardMove => {
            cfg.hazard_move_mode = match value {
                "stop" | "stop-on-hazard" => HazardMoveMode::StopOnHazard,
                "ricochet" => HazardMoveMode::Ricochet,
                "ricochet-wall" | "ricochet-walls-stop-void" => {
                    HazardMoveMode::RicochetWallsStopVoid
                }
                _ => return Err(format!("unknown hazard-move value '{value}'")),
            };
        }
        AxisId::Luck => {
            cfg.luck_mode = match value {
                "draw3-keep3" => LuckMode::Draw3Keep3,
                "draw2-keep3" => LuckMode::Draw2Keep3,
                "discard-draw" | "discard-and-draw" => LuckMode::DiscardAndDraw,
                "top-deck-power" => LuckMode::TopDeckPower,
                "sanctuary" => LuckMode::Sanctuary,
                _ => return Err(format!("unknown luck value '{value}'")),
            };
        }
        AxisId::SanctuarySlot => match value {
            "deviance" => {
                cfg.deviance_mode = DevianceMode::Sanctuary;
                if cfg.know_how_mode == KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveOnly;
                }
                if cfg.luck_mode == LuckMode::Sanctuary {
                    cfg.luck_mode = LuckMode::Draw3Keep3;
                }
            }
            "know-how" => {
                cfg.deviance_mode = DevianceMode::SwapCards;
                cfg.know_how_mode = KnowHowMode::Sanctuary;
                if cfg.luck_mode == LuckMode::Sanctuary {
                    cfg.luck_mode = LuckMode::Draw3Keep3;
                }
            }
            "luck" => {
                cfg.deviance_mode = DevianceMode::SwapCards;
                if cfg.know_how_mode == KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveOnly;
                }
                cfg.luck_mode = LuckMode::Sanctuary;
            }
            "none" => {
                cfg.deviance_mode = DevianceMode::SwapCards;
                if cfg.know_how_mode == KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveOnly;
                }
                if cfg.luck_mode == LuckMode::Sanctuary {
                    cfg.luck_mode = LuckMode::Draw3Keep3;
                }
            }
            _ => return Err(format!("unknown sanctuary-slot value '{value}'")),
        },
        AxisId::SanctuaryMode => {
            cfg.sanctuary_mode = match value {
                "perim-inhab" | "perimeter-and-inhabitants" => {
                    SanctuaryMode::PerimeterAndInhabitants
                }
                "perim-only" | "perimeter-only" => SanctuaryMode::PerimeterOnly,
                "self-or-perim" | "self-or-perimeter" => SanctuaryMode::SelfOrPerimeter,
                "self-and-perim" | "self-and-perimeter" => SanctuaryMode::SelfAndPerimeter,
                "self-only" => SanctuaryMode::SelfOnly,
                _ => return Err(format!("unknown sanctuary-mode value '{value}'")),
            };
        }
        AxisId::KnowHowOverride => match value {
            "remove-only" => {
                if cfg.know_how_mode != KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveOnly;
                }
            }
            "remove-and-draw" => {
                if cfg.know_how_mode != KnowHowMode::Sanctuary {
                    cfg.know_how_mode = KnowHowMode::RemoveAndDraw;
                }
            }
            _ => return Err(format!("unknown know-how-override value '{value}'")),
        },
        AxisId::Command => match value {
            "canonical" => {
                cfg.command_mode = CommandMode::Canonical;
                cfg.command_steps = 5;
            }
            "hijack-3" | "hijack3" => {
                cfg.command_mode = CommandMode::HijackScore;
                cfg.command_steps = 3;
            }
            "positional-3" | "pos3" => {
                cfg.command_mode = CommandMode::PositionalOnly;
                cfg.command_steps = 3;
            }
            _ => return Err(format!("unknown command value '{value}'")),
        },
        AxisId::DeckExhaustion => {
            cfg.deck_exhaustion_mode = match value {
                "reshuffle-sd" | "reshuffle-then-sudden-death" => {
                    DeckExhaustionMode::ReshuffleThenSuddenDeath
                }
                "no-reshuffle-sd" | "sudden-death-only" => DeckExhaustionMode::SuddenDeathOnly,
                "reshuffle" | "reshuffle-discard" => DeckExhaustionMode::ReshuffleDiscard,
                _ => return Err(format!("unknown deck-exhaustion value '{value}'")),
            };
        }
        AxisId::PowerUse => {
            cfg.optional_power = match value {
                "mandatory" => false,
                "optional" => true,
                _ => return Err(format!("unknown power-use value '{value}'")),
            };
        }
        AxisId::FreshHex => {
            cfg.fresh_hex_mode = match value {
                "off" => FreshHexMode::Off,
                "once-per-turn" => FreshHexMode::OncePerTurn,
                "exclude-start" | "exclude-turn-start" => FreshHexMode::ExcludeTurnStart,
                _ => return Err(format!("unknown fresh-hex value '{value}'")),
            };
        }
        AxisId::GoalSwap => {
            cfg.goal_swap_mode = match value {
                "blind-top" => GoalSwapMode::BlindTop,
                "draw2-pick1" => GoalSwapMode::Draw2Pick1,
                "crossroads3" => GoalSwapMode::Crossroads3,
                _ => return Err(format!("unknown goal-swap value '{value}'")),
            };
        }
        AxisId::Chapters => {
            cfg.chapters_mode = match value {
                "off" => ChaptersMode::Off,
                "midlife-50" => ChaptersMode::Midlife50,
                "late-twist-66" => ChaptersMode::LateTwist66,
                "three-act-33-66" => ChaptersMode::ThreeAct33_66,
                _ => return Err(format!("unknown chapters value '{value}'")),
            };
        }
        AxisId::SideHustle => {
            cfg.side_hustle_mode = match value {
                "off" => SideHustleMode::Off,
                "luck-only" => SideHustleMode::LuckOnly,
                "know-how-only" => SideHustleMode::KnowHowOnly,
                "greed-only" => SideHustleMode::GreedOnly,
                _ => return Err(format!("unknown side-hustle value '{value}'")),
            };
        }
        AxisId::GreedReinvention => {
            cfg.greed_reinvention = match value {
                "off" | "false" => false,
                "on" | "true" => true,
                _ => return Err(format!("unknown greed-reinvention value '{value}'")),
            };
        }
        AxisId::LastLap => {
            cfg.last_lap_finale = match value {
                "off" | "false" => false,
                "on" | "true" | "earliest-tie" => true,
                _ => return Err(format!("unknown last-lap value '{value}'")),
            };
        }
        AxisId::MidStride => {
            cfg.mid_stride_play = match value {
                "off" | "false" => false,
                "on" | "true" => true,
                _ => return Err(format!("unknown mid-stride value '{value}'")),
            };
        }
    }
    Ok(())
}
