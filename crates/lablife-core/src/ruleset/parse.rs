use super::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GoalSwapMode,
    HazardMoveMode, LuckMode, PhilosophyMode, RulesetError, RulesetSpec, SanctuaryScope,
    SideHustleMode, StealthMode,
};
use crate::axes::{AxisApplyError, AxisAssignment, AxisId};

fn unknown(axis: AxisId, value: &str) -> RulesetError {
    RulesetError::Axis(AxisApplyError::UnknownAxisValue {
        axis: axis.id(),
        value: value.to_owned(),
    })
}

fn norm_axis(assignment: &AxisAssignment, axis: AxisId) -> Result<&'static str, RulesetError> {
    let raw = assignment.get(axis).unwrap_or_else(|| axis.rules_default());
    axis.normalize_option(raw).ok_or_else(|| unknown(axis, raw))
}

fn parse_luck(norm: &'static str) -> Result<LuckMode, RulesetError> {
    match norm {
        "draw3-keep3" => Ok(LuckMode::Draw3Keep3),
        "draw2-keep3" => Ok(LuckMode::Draw2Keep3),
        "replace-hand" => Ok(LuckMode::ReplaceHand),
        other => Err(unknown(AxisId::Luck, other)),
    }
}

fn parse_phil(norm: &'static str) -> Result<PhilosophyMode, RulesetError> {
    match norm {
        "discard-blind-top" => Ok(PhilosophyMode::DiscardBlindTop),
        "discard-draw2-pick1" => Ok(PhilosophyMode::DiscardDraw2Pick1),
        "discard-draw1-hand" => Ok(PhilosophyMode::DiscardDraw1Hand),
        "keep-goal-hand" => Ok(PhilosophyMode::KeepGoalHand),
        other => Err(unknown(AxisId::Philosophy, other)),
    }
}

fn parse_scope(norm: &'static str, slot: &'static str) -> Result<SanctuaryScope, RulesetError> {
    match norm {
        "self-or-perim" => Ok(SanctuaryScope::SelfOrPerimeter),
        "self-and-perim" => Ok(SanctuaryScope::SelfAndPerimeter),
        "card-only" => Ok(SanctuaryScope::CardOnly),
        "self-or-card" => Ok(SanctuaryScope::SelfOrCard),
        "self-and-card" => Ok(SanctuaryScope::SelfAndCard),
        "none" => Err(RulesetError::MissingSanctuaryScope(slot)),
        other => Err(unknown(AxisId::SanctuaryMode, other)),
    }
}

fn parse_defense(assignment: &AxisAssignment) -> Result<DefenseSlot, RulesetError> {
    let slot = norm_axis(assignment, AxisId::SanctuarySlot)?;
    let raw_sm = assignment
        .get(AxisId::SanctuaryMode)
        .unwrap_or(if slot == "none" {
            "none"
        } else {
            AxisId::SanctuaryMode.rules_default()
        });
    let sm = AxisId::SanctuaryMode
        .normalize_option(raw_sm)
        .ok_or_else(|| unknown(AxisId::SanctuaryMode, raw_sm))?;
    let raw_lk = assignment.get(AxisId::Luck).unwrap_or(if slot == "luck" {
        "sanctuary"
    } else {
        AxisId::Luck.rules_default()
    });
    let lk = AxisId::Luck
        .normalize_option(raw_lk)
        .ok_or_else(|| unknown(AxisId::Luck, raw_lk))?;
    let raw_ph = assignment
        .get(AxisId::Philosophy)
        .unwrap_or(if slot == "philosophy" {
            "sanctuary"
        } else {
            AxisId::Philosophy.rules_default()
        });
    let ph = AxisId::Philosophy
        .normalize_option(raw_ph)
        .ok_or_else(|| unknown(AxisId::Philosophy, raw_ph))?;

    match slot {
        "none" => {
            if sm != "none" {
                return Err(RulesetError::UnexpectedSanctuaryScope(sm.to_owned()));
            }
            if lk == "sanctuary" {
                return Err(RulesetError::LuckSanctuaryConflict {
                    slot: "none",
                    luck: lk.to_owned(),
                });
            }
            if ph == "sanctuary" {
                return Err(RulesetError::PhilosophySanctuaryConflict {
                    slot: "none",
                    philosophy: ph.to_owned(),
                });
            }
            Ok(DefenseSlot::None {
                luck: parse_luck(lk)?,
                philosophy: parse_phil(ph)?,
            })
        }
        "know-how" => {
            let sanctuary = parse_scope(sm, "know-how")?;
            if lk == "sanctuary" {
                return Err(RulesetError::LuckSanctuaryConflict {
                    slot: "know-how",
                    luck: lk.to_owned(),
                });
            }
            if ph == "sanctuary" {
                return Err(RulesetError::PhilosophySanctuaryConflict {
                    slot: "know-how",
                    philosophy: ph.to_owned(),
                });
            }
            Ok(DefenseSlot::KnowHow {
                sanctuary,
                luck: parse_luck(lk)?,
                philosophy: parse_phil(ph)?,
            })
        }
        "luck" => {
            let sanctuary = parse_scope(sm, "luck")?;
            if lk != "sanctuary" {
                return Err(RulesetError::LuckSanctuaryConflict {
                    slot: "luck",
                    luck: lk.to_owned(),
                });
            }
            if ph == "sanctuary" {
                return Err(RulesetError::PhilosophySanctuaryConflict {
                    slot: "luck",
                    philosophy: ph.to_owned(),
                });
            }
            Ok(DefenseSlot::Luck {
                sanctuary,
                philosophy: parse_phil(ph)?,
            })
        }
        "philosophy" => {
            let sanctuary = parse_scope(sm, "philosophy")?;
            if ph != "sanctuary" {
                return Err(RulesetError::PhilosophySanctuaryConflict {
                    slot: "philosophy",
                    philosophy: ph.to_owned(),
                });
            }
            if lk == "sanctuary" {
                return Err(RulesetError::LuckSanctuaryConflict {
                    slot: "philosophy",
                    luck: lk.to_owned(),
                });
            }
            Ok(DefenseSlot::Philosophy {
                sanctuary,
                luck: parse_luck(lk)?,
            })
        }
        other => Err(unknown(AxisId::SanctuarySlot, other)),
    }
}

pub(super) fn try_from_axis_assignment(
    assignment: &AxisAssignment,
) -> Result<RulesetSpec, RulesetError> {
    let defense = parse_defense(assignment)?;
    let board = match norm_axis(assignment, AxisId::Board)? {
        "open" => BoardTopology::Open,
        "pm18" => BoardTopology::Playmat18,
        other => return Err(unknown(AxisId::Board, other)),
    };
    let hazard_move = match norm_axis(assignment, AxisId::HazardMove)? {
        "stop" => HazardMoveMode::Stop,
        "ricochet" => HazardMoveMode::Ricochet,
        other => return Err(unknown(AxisId::HazardMove, other)),
    };
    let fresh_hex = match norm_axis(assignment, AxisId::FreshHex)? {
        "off" => FreshHexMode::Off,
        "once-per-turn" => FreshHexMode::OncePerTurn,
        other => return Err(unknown(AxisId::FreshHex, other)),
    };
    let goal_swap = match norm_axis(assignment, AxisId::GoalSwap)? {
        "blind-top" => GoalSwapMode::BlindTop,
        "draw2-pick1" => GoalSwapMode::Draw2Pick1,
        "draw1-pick-hand" => GoalSwapMode::Draw1PickHand,
        "keep-goal-hand" => GoalSwapMode::KeepGoalHand,
        other => return Err(unknown(AxisId::GoalSwap, other)),
    };
    let command = match norm_axis(assignment, AxisId::Command)? {
        "canon5" => CommandMode::Canon5,
        "canon3" => CommandMode::Canon3,
        "hijack3" => CommandMode::Hijack3,
        other => return Err(unknown(AxisId::Command, other)),
    };
    let stealth = match norm_axis(assignment, AxisId::Stealth)? {
        "white-only" => StealthMode::WhiteOnly,
        "white-or-same-card" => StealthMode::WhiteOrSameCard,
        "same-card-only" => StealthMode::SameCardOnly,
        "local-teleport" => StealthMode::LocalTeleport,
        other => return Err(unknown(AxisId::Stealth, other)),
    };
    let charm = match norm_axis(assignment, AxisId::Charm)? {
        "flip-only" => CharmMode::FlipOnly,
        "peek-and-swap" => CharmMode::PeekAndSwap,
        "flip-and-peek" => CharmMode::FlipAndPeek,
        other => return Err(unknown(AxisId::Charm, other)),
    };
    let chapters = match norm_axis(assignment, AxisId::Chapters)? {
        "off" => ChaptersMode::Off,
        "midlife-50" => ChaptersMode::Midlife50,
        "late-twist-66" => ChaptersMode::LateTwist66,
        "three-act-33-66" => ChaptersMode::ThreeAct3366,
        other => return Err(unknown(AxisId::Chapters, other)),
    };
    let side_hustle = match norm_axis(assignment, AxisId::SideHustle)? {
        "off" => SideHustleMode::Off,
        "luck-only" => SideHustleMode::LuckOnly,
        "know-how-only" => SideHustleMode::KnowHowOnly,
        "greed-only" => SideHustleMode::GreedOnly,
        other => return Err(unknown(AxisId::SideHustle, other)),
    };
    let greed_reinvention = match norm_axis(assignment, AxisId::GreedReinvention)? {
        "on" => true,
        "off" => false,
        other => return Err(unknown(AxisId::GreedReinvention, other)),
    };

    Ok(RulesetSpec {
        board,
        hazard_move,
        fresh_hex,
        goal_swap,
        defense,
        command,
        stealth,
        charm,
        chapters,
        side_hustle,
        greed_reinvention,
    })
}
