use super::types::{BoardId, TargetLadderOption};
use lablife_audience::RulesetAxes;
use lablife_core::TurnOrderMode;

const fn baseline_target_points(
    player_count: usize,
    turn_order: TurnOrderMode,
    mismatch_points: i16,
    dead_end_penalty: i16,
    void_points: i16,
) -> i16 {
    let base: i16 = match player_count {
        2 => 14,
        3 => 13,
        4 => 12,
        5 => 11,
        _ => 9,
    };
    let turn_adj: i16 = match turn_order {
        TurnOrderMode::MoveThenPlay => -2,
        TurnOrderMode::PlayThenMove => 0,
        TurnOrderMode::ChoicePerTurn => 1,
    };
    let haz_adj: i16 = (if mismatch_points == 0 {
        2
    } else if void_points < 0 {
        -1
    } else {
        0
    }) + if dead_end_penalty == 0 { 1 } else { 0 };
    let total = base + turn_adj + haz_adj;
    if total < 7 {
        7
    } else if total > 18 {
        18
    } else {
        total
    }
}


#[must_use]
pub fn effective_know_how(slot: &str, kh_ov: &str) -> &'static str {
    if slot == "know-how" {
        ""
    } else if slot == "deviance" {
        if kh_ov == "remove-only" {
            "remove-only"
        } else {
            "remove-and-draw"
        }
    } else if kh_ov == "remove-and-draw" {
        "remove-and-draw"
    } else {
        "remove-only"
    }
}

#[must_use]
pub fn effective_deck_exhaustion(deck: &str) -> &'static str {
    if deck == "no-reshuffle-sd" {
        "no-reshuffle-sd"
    } else {
        "reshuffle"
    }
}

#[must_use]
pub fn effective_move_steps(_ms: &str) -> &'static str {
    "5"
}

#[must_use]
pub fn effective_power_use(pu: &str) -> &'static str {
    if pu == "optional" {
        "optional"
    } else {
        "mandatory"
    }
}

#[must_use]
pub fn effective_fresh_hex(fh: &str) -> &'static str {
    match fh {
        "once-per-turn" => "once-per-turn",
        "exclude-turn-start" => "exclude-turn-start",
        _ => "off",
    }
}

#[must_use]
pub fn effective_goal_swap(void_rule: &str, gs: &str) -> &'static str {
    if void_rule != "optional-swap" {
        return "blind-top";
    }
    match gs {
        "draw2-pick1" => "draw2-pick1",
        "crossroads3" => "crossroads3",
        _ => "blind-top",
    }
}

#[must_use]
pub fn is_zero_void_hazard(hazards: &str) -> bool {
    matches!(hazards, "canonical" | "mismatch-only")
}

#[must_use]
pub fn semantic_cell_key(axes: &RulesetAxes, players: usize, target: i16) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        axes.board,
        axes.turn_order,
        axes.hazards,
        axes.void_rule,
        axes.hazard_move,
        axes.luck,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.command,
        effective_know_how(&axes.sanctuary_slot, &axes.know_how_override),
        effective_deck_exhaustion(&axes.deck_exhaustion),
        effective_move_steps(&axes.move_steps),
        effective_power_use(&axes.power_use),
        effective_fresh_hex(&axes.fresh_hex),
        effective_goal_swap(&axes.void_rule, &axes.goal_swap),
        players,
        target
    )
}

#[must_use]
pub fn resolve_auto_targets(turn_order: &str, hazards: &str, offset: i16) -> [i16; 7] {
    let to_enum = match turn_order {
        "move-first" => TurnOrderMode::MoveThenPlay,
        "play-then-move" => TurnOrderMode::PlayThenMove,
        _ => TurnOrderMode::ChoicePerTurn,
    };
    let (mp, de, vp) = match hazards {
        "physical-only" => (0, -1, -1),
        "mismatch-only" => (-1, 0, 0),
        "all-three" => (-1, -1, -1),
        _ => (-1, -1, 0),
    };
    let max_t = if offset > 0 { 20 } else { 18 };
    let mut out = [0i16; 7];
    for (p, slot) in out.iter_mut().enumerate().skip(2) {
        let vel_adj: i16 = match (turn_order, p) {
            ("move-first", 6) => 1,
            ("move-first", 5) => -1,
            ("move-first", _) => -2,
            ("choice", 6) => 3,
            ("choice", _) => 2,
            _ => 0,
        };
        let base_t = (baseline_target_points(p, to_enum, mp, de, vp) + vel_adj).clamp(7, 18);
        *slot = (base_t + offset).clamp(7, max_t);
    }
    out
}

#[must_use]
pub fn resolve_targets(turn_order: &str, hazards: &str, ladder: &TargetLadderOption) -> [i16; 7] {
    if ladder.mode == "fixed"
        && let Some(map) = &ladder.targets
    {
        let mut out = [0i16; 7];
        for (p, def) in [(2, 24), (3, 20), (4, 18), (5, 16), (6, 15)] {
            let v = map.get(&p.to_string()).copied().unwrap_or(def);
            out[p] = v.clamp(7, 36);
        }
        return out;
    }
    resolve_auto_targets(turn_order, hazards, ladder.auto_offset.unwrap_or(0))
}

#[must_use]
pub fn target_segment_for(ladder: &TargetLadderOption) -> String {
    if ladder.mode == "fixed" {
        format!("0-to-{}", ladder.id)
    } else {
        ladder.auto_offset.unwrap_or(0).to_string()
    }
}

#[must_use]
pub fn full_key(ax: &RulesetAxes, target_seg: &str) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        ax.board,
        ax.turn_order,
        ax.hazards,
        ax.void_rule,
        ax.hazard_move,
        ax.luck,
        ax.sanctuary_slot,
        ax.sanctuary_mode,
        ax.command,
        ax.know_how_override,
        ax.deck_exhaustion,
        effective_move_steps(&ax.move_steps),
        effective_power_use(&ax.power_use),
        effective_fresh_hex(&ax.fresh_hex),
        effective_goal_swap(&ax.void_rule, &ax.goal_swap),
        target_seg
    )
}

pub(super) fn read_axis_for_interaction<'a>(ax: &'a RulesetAxes, axis: &str) -> &'a str {
    match axis {
        "board" => &ax.board,
        "turn_order" => &ax.turn_order,
        "hazards" => &ax.hazards,
        "void_rule" => &ax.void_rule,
        "hazard_move" => &ax.hazard_move,
        "luck" => &ax.luck,
        "sanctuary_slot" => &ax.sanctuary_slot,
        "sanctuary_mode" => &ax.sanctuary_mode,
        "know_how_override" => effective_know_how(&ax.sanctuary_slot, &ax.know_how_override),
        "command" => &ax.command,
        "deck_exhaustion" => effective_deck_exhaustion(&ax.deck_exhaustion),
        "move_steps" => effective_move_steps(&ax.move_steps),
        "power_use" => effective_power_use(&ax.power_use),
        "fresh_hex" => effective_fresh_hex(&ax.fresh_hex),
        "goal_swap" => effective_goal_swap(&ax.void_rule, &ax.goal_swap),
        _ => "",
    }
}

#[must_use]
pub fn format_decoupled_label(ax: &RulesetAxes, board: BoardId, targets_by_p: &[i16; 7]) -> String {
    let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);
    let eff_ms = effective_move_steps(&ax.move_steps);
    let eff_pu = effective_power_use(&ax.power_use);
    let eff_fh = effective_fresh_hex(&ax.fresh_hex);
    let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
    let kh_part = if ax.know_how_override.is_empty() {
        String::new()
    } else {
        format!("({})", ax.know_how_override)
    };
    let deck_part = if eff_deck == "no-reshuffle-sd" {
        " · no-reshuffle"
    } else {
        ""
    };
    let steps_part = if eff_ms == "5" {
        String::new()
    } else {
        format!(" · {eff_ms}step")
    };
    let pu_part = if eff_pu == "optional" { " · opt-pwr" } else { "" };
    let fh_part = if eff_fh == "off" {
        String::new()
    } else {
        format!(" · fh:{eff_fh}")
    };
    let gs_part = if eff_gs == "blind-top" {
        String::new()
    } else {
        format!(" · gs:{eff_gs}")
    };
    format!(
        "{} · {} · {} · {} · {} · {} · {}:{}{kh_part} · {}{deck_part}{steps_part}{pu_part}{fh_part}{gs_part} · T*:{}/{}/{}/{}/{}",
        board.label(),
        ax.turn_order,
        ax.hazards,
        ax.void_rule,
        ax.hazard_move,
        ax.luck,
        ax.sanctuary_slot,
        ax.sanctuary_mode,
        ax.command,
        targets_by_p[2],
        targets_by_p[3],
        targets_by_p[4],
        targets_by_p[5],
        targets_by_p[6],
    )
}
