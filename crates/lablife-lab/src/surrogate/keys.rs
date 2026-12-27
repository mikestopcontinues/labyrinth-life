use super::types::{BoardId, TargetLadderOption};
use lablife_audience::{RulesetAxes, count_rules_weight, try_build_ruleset_from_axes};
use lablife_core::TurnOrderMode;
use std::fmt::Write as _;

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
pub fn effective_market_mode(m: &str) -> &'static str {
    match m {
        "open2" | "open-2" => "open-2",
        "open3" | "open-3" => "open-3",
        _ => "blind-deck",
    }
}

#[must_use]
pub fn effective_chapters_mode(c: &str) -> &'static str {
    match c {
        "midlife-50" => "midlife-50",
        "late-twist-66" => "late-twist-66",
        "three-act-33-66" => "three-act-33-66",
        _ => "off",
    }
}

#[must_use]
pub fn effective_side_hustle_mode(s: &str) -> &'static str {
    match s {
        "luck-only" => "luck-only",
        "know-how-only" => "know-how-only",
        "greed-only" => "greed-only",
        _ => "off",
    }
}

#[must_use]
pub fn effective_greed_reinvention(g: &str) -> &'static str {
    if g == "on" { "on" } else { "off" }
}

#[must_use]
pub fn effective_last_lap_finale(l: &str) -> &'static str {
    if matches!(l, "on" | "earliest-tie") {
        "on"
    } else {
        "off"
    }
}

#[must_use]
pub fn effective_mid_stride_play(m: &str) -> &'static str {
    if m == "on" { "on" } else { "off" }
}

#[must_use]
pub fn effective_creativity_mode(market_mode: &str, c: &str) -> &'static str {
    if effective_market_mode(market_mode) != "blind-deck" && c == "board-or-market" {
        "board-or-market"
    } else {
        "board-only"
    }
}

#[must_use]
pub fn effective_faith_mode(f: &str) -> &'static str {
    if f == "table-goal-fallback" {
        "table-goal-fallback"
    } else {
        "own-goal-only"
    }
}

#[must_use]
pub fn effective_two_player_mode(tp: &str) -> &'static str {
    match tp {
        "twin-explorers-min" => "twin-explorers-min",
        "twin-explorers-sum" => "twin-explorers-sum",
        _ => "standard",
    }
}

#[must_use]
pub fn is_zero_void_hazard(hazards: &str) -> bool {
    matches!(hazards, "canonical" | "mismatch-only")
}

#[must_use]
pub fn rule_only_key(axes: &RulesetAxes) -> String {
    let eff_mkt = effective_market_mode(&axes.market_mode);
    let eff_kh = effective_know_how(&axes.sanctuary_slot, &axes.know_how_override);
    let eff_deck = effective_deck_exhaustion(&axes.deck_exhaustion);
    [
        axes.board.as_str(),
        &axes.turn_order,
        &axes.hazards,
        &axes.void_rule,
        &axes.hazard_move,
        &axes.luck,
        &axes.sanctuary_slot,
        &axes.sanctuary_mode,
        &axes.command,
        eff_kh,
        eff_deck,
        effective_move_steps(&axes.move_steps),
        effective_power_use(&axes.power_use),
        effective_fresh_hex(&axes.fresh_hex),
        effective_goal_swap(&axes.void_rule, &axes.goal_swap),
        eff_mkt,
        effective_chapters_mode(&axes.chapters_mode),
        effective_side_hustle_mode(&axes.side_hustle_mode),
        effective_greed_reinvention(&axes.greed_reinvention),
        effective_last_lap_finale(&axes.last_lap_finale),
        effective_mid_stride_play(&axes.mid_stride_play),
        effective_creativity_mode(eff_mkt, &axes.creativity_mode),
        effective_faith_mode(&axes.faith_mode),
        effective_two_player_mode(&axes.two_player_mode),
    ]
    .join("|")
}

#[must_use]
pub fn semantic_cell_key(axes: &RulesetAxes, players: usize, target: i16) -> String {
    format!("{}|{players}|{target}", rule_only_key(axes))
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

/// Formats the canonical 25-segment `|`-delimited config key (24 normalized ruleset axes + `target_seg`).
#[must_use]
pub fn full_key(ax: &RulesetAxes, target_seg: &str) -> String {
    let eff_mkt = effective_market_mode(&ax.market_mode);
    let eff_kh = effective_know_how(&ax.sanctuary_slot, &ax.know_how_override);
    let eff_deck = if effective_deck_exhaustion(&ax.deck_exhaustion) == "no-reshuffle-sd" {
        "no-reshuffle-sd"
    } else {
        ""
    };
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        ax.board,
        ax.turn_order,
        ax.hazards,
        ax.void_rule,
        ax.hazard_move,
        ax.luck,
        ax.sanctuary_slot,
        ax.sanctuary_mode,
        ax.command,
        eff_kh,
        eff_deck,
        effective_move_steps(&ax.move_steps),
        effective_power_use(&ax.power_use),
        effective_fresh_hex(&ax.fresh_hex),
        effective_goal_swap(&ax.void_rule, &ax.goal_swap),
        eff_mkt,
        effective_chapters_mode(&ax.chapters_mode),
        effective_side_hustle_mode(&ax.side_hustle_mode),
        effective_greed_reinvention(&ax.greed_reinvention),
        effective_last_lap_finale(&ax.last_lap_finale),
        effective_mid_stride_play(&ax.mid_stride_play),
        effective_creativity_mode(eff_mkt, &ax.creativity_mode),
        effective_faith_mode(&ax.faith_mode),
        effective_two_player_mode(&ax.two_player_mode),
        target_seg
    )
}

#[must_use]
pub fn format_opt_config_key(ax: &RulesetAxes) -> String {
    full_key(ax, "opt")
}

/// Parses a canonical 25-segment `|`-delimited config key into normalized `RulesetAxes`.
#[must_use]
pub fn parse_config_key_axes(key: &str) -> Option<RulesetAxes> {
    let p: Vec<&str> = key.split('|').collect();
    if p.len() != 25 {
        return None;
    }
    let eff_mkt = effective_market_mode(p[15]);
    let eff_kh = effective_know_how(p[6], p[9]);
    let eff_deck = if effective_deck_exhaustion(p[10]) == "no-reshuffle-sd" {
        "no-reshuffle-sd"
    } else {
        ""
    };
    let mut axes = RulesetAxes {
        board: p[0].to_owned(),
        turn_order: p[1].to_owned(),
        hazards: p[2].to_owned(),
        void_rule: p[3].to_owned(),
        hazard_move: p[4].to_owned(),
        luck: p[5].to_owned(),
        sanctuary_slot: p[6].to_owned(),
        sanctuary_mode: p[7].to_owned(),
        command: p[8].to_owned(),
        rules_weight: 0,
        know_how_override: eff_kh.to_owned(),
        deck_exhaustion: eff_deck.to_owned(),
        target_offset: 0,
        move_steps: effective_move_steps(p[11]).to_owned(),
        power_use: effective_power_use(p[12]).to_owned(),
        fresh_hex: effective_fresh_hex(p[13]).to_owned(),
        goal_swap: effective_goal_swap(p[3], p[14]).to_owned(),
        market_mode: eff_mkt.to_owned(),
        chapters_mode: effective_chapters_mode(p[16]).to_owned(),
        side_hustle_mode: effective_side_hustle_mode(p[17]).to_owned(),
        greed_reinvention: effective_greed_reinvention(p[18]).to_owned(),
        last_lap_finale: effective_last_lap_finale(p[19]).to_owned(),
        mid_stride_play: effective_mid_stride_play(p[20]).to_owned(),
        creativity_mode: effective_creativity_mode(eff_mkt, p[21]).to_owned(),
        faith_mode: effective_faith_mode(p[22]).to_owned(),
        two_player_mode: effective_two_player_mode(p[23]).to_owned(),
    };
    axes.rules_weight = count_rules_weight(&axes);
    Some(axes)
}

/// Strictly parses a 25-segment `|`-delimited config key without silently coercing invalid or
/// incoherent axis values into defaults, validating the raw segments via `try_build_ruleset_from_axes`.
pub fn parse_config_key_axes_strict(key: &str) -> Result<RulesetAxes, String> {
    let p: Vec<&str> = key.split('|').collect();
    if p.len() != 25 {
        return Err(format!("expected 25 key segments, got {}", p.len()));
    }
    let raw = RulesetAxes {
        board: p[0].to_owned(),
        turn_order: p[1].to_owned(),
        hazards: p[2].to_owned(),
        void_rule: p[3].to_owned(),
        hazard_move: p[4].to_owned(),
        luck: p[5].to_owned(),
        sanctuary_slot: p[6].to_owned(),
        sanctuary_mode: p[7].to_owned(),
        command: p[8].to_owned(),
        rules_weight: 0,
        know_how_override: p[9].to_owned(),
        deck_exhaustion: p[10].to_owned(),
        target_offset: 0,
        move_steps: p[11].to_owned(),
        power_use: p[12].to_owned(),
        fresh_hex: p[13].to_owned(),
        goal_swap: p[14].to_owned(),
        market_mode: p[15].to_owned(),
        chapters_mode: p[16].to_owned(),
        side_hustle_mode: p[17].to_owned(),
        greed_reinvention: p[18].to_owned(),
        last_lap_finale: p[19].to_owned(),
        mid_stride_play: p[20].to_owned(),
        creativity_mode: p[21].to_owned(),
        faith_mode: p[22].to_owned(),
        two_player_mode: p[23].to_owned(),
    };
    try_build_ruleset_from_axes(&raw).map_err(|e| e.to_string())?;
    parse_config_key_axes(key).ok_or_else(|| "failed to normalize validated config key".to_owned())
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
        "market_mode" => effective_market_mode(&ax.market_mode),
        "chapters_mode" => effective_chapters_mode(&ax.chapters_mode),
        "side_hustle_mode" => effective_side_hustle_mode(&ax.side_hustle_mode),
        "greed_reinvention" => effective_greed_reinvention(&ax.greed_reinvention),
        "last_lap_finale" => effective_last_lap_finale(&ax.last_lap_finale),
        "mid_stride_play" => effective_mid_stride_play(&ax.mid_stride_play),
        "creativity_mode" => effective_creativity_mode(&ax.market_mode, &ax.creativity_mode),
        "faith_mode" => effective_faith_mode(&ax.faith_mode),
        "two_player_mode" => effective_two_player_mode(&ax.two_player_mode),
        _ => "",
    }
}

#[must_use]
pub fn format_decoupled_label(ax: &RulesetAxes, board: BoardId, targets_by_p: &[i16; 7]) -> String {
    let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);
    let eff_pu = effective_power_use(&ax.power_use);
    let eff_fh = effective_fresh_hex(&ax.fresh_hex);
    let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
    let eff_mkt = effective_market_mode(&ax.market_mode);
    let eff_ch = effective_chapters_mode(&ax.chapters_mode);
    let eff_sh = effective_side_hustle_mode(&ax.side_hustle_mode);
    let eff_gr = effective_greed_reinvention(&ax.greed_reinvention);
    let eff_ll = effective_last_lap_finale(&ax.last_lap_finale);
    let eff_ms = effective_mid_stride_play(&ax.mid_stride_play);
    let eff_cr = effective_creativity_mode(eff_mkt, &ax.creativity_mode);
    let eff_fa = effective_faith_mode(&ax.faith_mode);
    let eff_tp = effective_two_player_mode(&ax.two_player_mode);
    let mut extras = String::new();
    if eff_deck == "no-reshuffle-sd" {
        extras.push_str(" · no-reshuffle");
    }
    if eff_pu == "optional" {
        extras.push_str(" · opt-pwr");
    }
    if eff_fh != "off" {
        let _ = write!(extras, " · fh:{eff_fh}");
    }
    if eff_gs != "blind-top" {
        let _ = write!(extras, " · gs:{eff_gs}");
    }
    if eff_mkt != "blind-deck" {
        let _ = write!(extras, " · mkt:{eff_mkt}");
    }
    if eff_ch != "off" {
        let _ = write!(extras, " · ch:{eff_ch}");
    }
    if eff_sh != "off" {
        let _ = write!(extras, " · sh:{eff_sh}");
    }
    if eff_gr == "on" {
        extras.push_str(" · greed+");
    }
    if eff_ll == "on" {
        extras.push_str(" · last-lap");
    }
    if eff_ms == "on" {
        extras.push_str(" · mid-stride");
    }
    if eff_cr != "board-only" {
        extras.push_str(" · creat:mkt");
    }
    if eff_fa != "own-goal-only" {
        extras.push_str(" · faith:tbl");
    }
    if eff_tp != "standard" {
        let _ = write!(extras, " · 2p:{eff_tp}");
    }
    let kh_part = if ax.know_how_override.is_empty() {
        String::new()
    } else {
        format!("({})", ax.know_how_override)
    };
    format!(
        "{} · {} · {} · {} · {} · {} · {}:{}{kh_part} · {}{extras} · T*:{}/{}/{}/{}",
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
    )
}
