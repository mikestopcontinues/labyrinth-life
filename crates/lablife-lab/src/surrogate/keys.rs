use super::types::{BoardId, TargetLadderOption};
use lablife_audience::{RulesetAxes, count_rules_weight, try_build_ruleset_from_axes};
use lablife_core::{AxisId, TurnOrderMode, hazard_channels};
use std::fmt::Write as _;

pub const fn baseline_target_points(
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
    AxisId::PowerUse.normalize_or_default(pu)
}

#[must_use]
pub fn effective_fresh_hex(fh: &str) -> &'static str {
    AxisId::FreshHex.normalize_or_default(fh)
}

#[must_use]
pub fn effective_goal_swap(void_rule: &str, gs: &str) -> &'static str {
    if void_rule != "optional-swap" {
        return AxisId::GoalSwap.rules_default();
    }
    AxisId::GoalSwap.normalize_or_default(gs)
}

#[must_use]
pub fn effective_market_mode(m: &str) -> &'static str {
    AxisId::Market.normalize_or_default(m)
}

#[must_use]
pub fn effective_chapters_mode(c: &str) -> &'static str {
    AxisId::Chapters.normalize_or_default(c)
}

#[must_use]
pub fn effective_side_hustle_mode(s: &str) -> &'static str {
    AxisId::SideHustle.normalize_or_default(s)
}

#[must_use]
pub fn effective_greed_reinvention(g: &str) -> &'static str {
    AxisId::GreedReinvention.normalize_or_default(g)
}

#[must_use]
pub fn effective_last_lap_finale(l: &str) -> &'static str {
    AxisId::LastLap.normalize_or_default(l)
}

#[must_use]
pub fn effective_mid_stride_play(m: &str) -> &'static str {
    AxisId::MidStride.normalize_or_default(m)
}

#[must_use]
pub fn effective_creativity_mode(market_mode: &str, c: &str) -> &'static str {
    if effective_market_mode(market_mode) != "blind-deck"
        && AxisId::Creativity.normalize_option(c) == Some("board-or-market")
    {
        "board-or-market"
    } else {
        AxisId::Creativity.rules_default()
    }
}

#[must_use]
pub fn effective_faith_mode(f: &str) -> &'static str {
    AxisId::Faith.normalize_or_default(f)
}

#[must_use]
pub fn effective_two_player_mode(tp: &str) -> &'static str {
    AxisId::TwoPlayerMode.normalize_or_default(tp)
}

#[must_use]
pub fn is_zero_void_hazard(hazards: &str) -> bool {
    hazard_channels(hazards).is_some_and(|(_, _, nv)| nv == 0)
}

/// Zero-allocation borrowed view of all 24 canonicalized ruleset axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalizedAxes<'a> {
    pub board: &'a str,
    pub turn_order: &'a str,
    pub hazards: &'a str,
    pub void_rule: &'a str,
    pub hazard_move: &'a str,
    pub luck: &'a str,
    pub sanctuary_slot: &'a str,
    pub sanctuary_mode: &'a str,
    pub command: &'a str,
    pub know_how_override: &'a str,
    pub deck_exhaustion: &'a str,
    pub move_steps: &'a str,
    pub power_use: &'a str,
    pub fresh_hex: &'a str,
    pub goal_swap: &'a str,
    pub market_mode: &'a str,
    pub chapters_mode: &'a str,
    pub side_hustle_mode: &'a str,
    pub greed_reinvention: &'a str,
    pub last_lap_finale: &'a str,
    pub mid_stride_play: &'a str,
    pub creativity_mode: &'a str,
    pub faith_mode: &'a str,
    pub two_player_mode: &'a str,
}

impl<'a> NormalizedAxes<'a> {
    /// Normalizes all 24 axes from a borrowed `RulesetAxes` without heap allocations.
    #[must_use]
    pub fn from_axes(ax: &'a RulesetAxes) -> Self {
        let market_mode = effective_market_mode(&ax.market_mode);
        Self {
            board: ax.board.as_str(),
            turn_order: ax.turn_order.as_str(),
            hazards: ax.hazards.as_str(),
            void_rule: ax.void_rule.as_str(),
            hazard_move: ax.hazard_move.as_str(),
            luck: ax.luck.as_str(),
            sanctuary_slot: ax.sanctuary_slot.as_str(),
            sanctuary_mode: ax.sanctuary_mode.as_str(),
            command: ax.command.as_str(),
            know_how_override: effective_know_how(&ax.sanctuary_slot, &ax.know_how_override),
            deck_exhaustion: effective_deck_exhaustion(&ax.deck_exhaustion),
            move_steps: effective_move_steps(&ax.move_steps),
            power_use: effective_power_use(&ax.power_use),
            fresh_hex: effective_fresh_hex(&ax.fresh_hex),
            goal_swap: effective_goal_swap(&ax.void_rule, &ax.goal_swap),
            market_mode,
            chapters_mode: effective_chapters_mode(&ax.chapters_mode),
            side_hustle_mode: effective_side_hustle_mode(&ax.side_hustle_mode),
            greed_reinvention: effective_greed_reinvention(&ax.greed_reinvention),
            last_lap_finale: effective_last_lap_finale(&ax.last_lap_finale),
            mid_stride_play: effective_mid_stride_play(&ax.mid_stride_play),
            creativity_mode: effective_creativity_mode(market_mode, &ax.creativity_mode),
            faith_mode: effective_faith_mode(&ax.faith_mode),
            two_player_mode: effective_two_player_mode(&ax.two_player_mode),
        }
    }

    fn from_key_segments(p: &[&'a str]) -> Option<Self> {
        if p.len() != 25 {
            return None;
        }
        let market_mode = effective_market_mode(p[15]);
        Some(Self {
            board: p[0],
            turn_order: p[1],
            hazards: p[2],
            void_rule: p[3],
            hazard_move: p[4],
            luck: p[5],
            sanctuary_slot: p[6],
            sanctuary_mode: p[7],
            command: p[8],
            know_how_override: effective_know_how(p[6], p[9]),
            deck_exhaustion: effective_deck_exhaustion(p[10]),
            move_steps: effective_move_steps(p[11]),
            power_use: effective_power_use(p[12]),
            fresh_hex: effective_fresh_hex(p[13]),
            goal_swap: effective_goal_swap(p[3], p[14]),
            market_mode,
            chapters_mode: effective_chapters_mode(p[16]),
            side_hustle_mode: effective_side_hustle_mode(p[17]),
            greed_reinvention: effective_greed_reinvention(p[18]),
            last_lap_finale: effective_last_lap_finale(p[19]),
            mid_stride_play: effective_mid_stride_play(p[20]),
            creativity_mode: effective_creativity_mode(market_mode, p[21]),
            faith_mode: effective_faith_mode(p[22]),
            two_player_mode: effective_two_player_mode(p[23]),
        })
    }

    #[must_use]
    pub fn deck_exhaustion_key_segment(&self) -> &'static str {
        if self.deck_exhaustion == "no-reshuffle-sd" {
            "no-reshuffle-sd"
        } else {
            ""
        }
    }

    /// Materializes a canonicalized owned `RulesetAxes` with explicit canonical `deck_exhaustion`
    /// (`"reshuffle"` / `"no-reshuffle-sd"`) and recomputed `rules_weight`.
    #[must_use]
    pub fn to_canonical_ruleset_axes(&self) -> RulesetAxes {
        let mut axes = self.into_key_ruleset_axes();
        self.deck_exhaustion.clone_into(&mut axes.deck_exhaustion);
        axes.rules_weight = count_rules_weight(&axes);
        axes
    }

    /// Materializes an owned `RulesetAxes` using the compact key segment for `deck_exhaustion`
    /// (`""` for default reshuffle, `"no-reshuffle-sd"` otherwise) matching `parse_config_key_axes`.
    #[must_use]
    #[allow(clippy::wrong_self_convention)]
    pub fn into_key_ruleset_axes(&self) -> RulesetAxes {
        let mut axes = RulesetAxes {
            board: self.board.to_owned(),
            turn_order: self.turn_order.to_owned(),
            hazards: self.hazards.to_owned(),
            void_rule: self.void_rule.to_owned(),
            hazard_move: self.hazard_move.to_owned(),
            luck: self.luck.to_owned(),
            sanctuary_slot: self.sanctuary_slot.to_owned(),
            sanctuary_mode: self.sanctuary_mode.to_owned(),
            command: self.command.to_owned(),
            rules_weight: 0,
            know_how_override: self.know_how_override.to_owned(),
            deck_exhaustion: self.deck_exhaustion_key_segment().to_owned(),
            target_offset: 0,
            move_steps: self.move_steps.to_owned(),
            power_use: self.power_use.to_owned(),
            fresh_hex: self.fresh_hex.to_owned(),
            goal_swap: self.goal_swap.to_owned(),
            market_mode: self.market_mode.to_owned(),
            chapters_mode: self.chapters_mode.to_owned(),
            side_hustle_mode: self.side_hustle_mode.to_owned(),
            greed_reinvention: self.greed_reinvention.to_owned(),
            last_lap_finale: self.last_lap_finale.to_owned(),
            mid_stride_play: self.mid_stride_play.to_owned(),
            creativity_mode: self.creativity_mode.to_owned(),
            faith_mode: self.faith_mode.to_owned(),
            two_player_mode: self.two_player_mode.to_owned(),
        };
        axes.rules_weight = count_rules_weight(&axes);
        axes
    }

    /// Returns the canonical `slot|mode|know_how_override` composite key.
    #[must_use]
    pub fn sk_key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.sanctuary_slot, self.sanctuary_mode, self.know_how_override
        )
    }

    /// Returns the canonical `luck|slot|mode|know_how_override` composite key.
    #[must_use]
    pub fn combo_key(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.luck, self.sanctuary_slot, self.sanctuary_mode, self.know_how_override
        )
    }

    /// Returns the composite hazard/void/goal-swap/market/creativity lookup tuple.
    #[must_use]
    pub fn hv_key(&self) -> (String, String, String, String, String) {
        (
            self.hazards.to_owned(),
            self.void_rule.to_owned(),
            self.goal_swap.to_owned(),
            self.market_mode.to_owned(),
            self.creativity_mode.to_owned(),
        )
    }

    /// Reads any normalized axis value by its canonical `FeaturePlanSpec` axis key.
    #[must_use]
    pub fn axis_value(&self, axis: &str) -> &'a str {
        match axis {
            "board" => self.board,
            "turn_order" => self.turn_order,
            "hazards" => self.hazards,
            "void_rule" => self.void_rule,
            "hazard_move" => self.hazard_move,
            "luck" => self.luck,
            "sanctuary_slot" => self.sanctuary_slot,
            "sanctuary_mode" => self.sanctuary_mode,
            "know_how_override" => self.know_how_override,
            "command" => self.command,
            "deck_exhaustion" => self.deck_exhaustion,
            "move_steps" => self.move_steps,
            "power_use" => self.power_use,
            "fresh_hex" => self.fresh_hex,
            "goal_swap" => self.goal_swap,
            "market_mode" => self.market_mode,
            "chapters_mode" => self.chapters_mode,
            "side_hustle_mode" => self.side_hustle_mode,
            "greed_reinvention" => self.greed_reinvention,
            "last_lap_finale" => self.last_lap_finale,
            "mid_stride_play" => self.mid_stride_play,
            "creativity_mode" => self.creativity_mode,
            "faith_mode" => self.faith_mode,
            "two_player_mode" => self.two_player_mode,
            _ => "",
        }
    }
    fn rule_segments(&self) -> [&'a str; 24] {
        [
            self.board,
            self.turn_order,
            self.hazards,
            self.void_rule,
            self.hazard_move,
            self.luck,
            self.sanctuary_slot,
            self.sanctuary_mode,
            self.command,
            self.know_how_override,
            self.deck_exhaustion,
            self.move_steps,
            self.power_use,
            self.fresh_hex,
            self.goal_swap,
            self.market_mode,
            self.chapters_mode,
            self.side_hustle_mode,
            self.greed_reinvention,
            self.last_lap_finale,
            self.mid_stride_play,
            self.creativity_mode,
            self.faith_mode,
            self.two_player_mode,
        ]
    }
}

#[must_use]
pub fn rule_only_key(axes: &RulesetAxes) -> String {
    NormalizedAxes::from_axes(axes).rule_segments().join("|")
}

#[must_use]
pub fn semantic_cell_key(axes: &RulesetAxes, players: usize, target: i16) -> String {
    format!("{}|{players}|{target}", rule_only_key(axes))
}

#[must_use]
pub fn resolve_auto_targets(turn_order: &str, hazards: &str, offset: i16) -> [i16; 7] {
    let to_norm = AxisId::TurnOrder.normalize_option(turn_order);
    let to_enum = match to_norm {
        Some("move-first") => TurnOrderMode::MoveThenPlay,
        Some("play-then-move") => TurnOrderMode::PlayThenMove,
        _ => TurnOrderMode::ChoicePerTurn,
    };
    let (nm, nd, nv) = hazard_channels(hazards).unwrap_or((1, 1, 0));
    let (mp, de, vp) = (-i16::from(nm), -i16::from(nd), -i16::from(nv));
    let max_t = if offset > 0 { 20 } else { 18 };
    let mut out = [0i16; 7];
    for (p, slot) in out.iter_mut().enumerate().skip(2) {
        let vel_adj: i16 = match (to_norm, p) {
            (Some("move-first"), 6) => 1,
            (Some("move-first"), 5) => -1,
            (Some("move-first"), _) => -2,
            (Some("choice"), 6) => 3,
            (Some("choice"), _) => 2,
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
    let n = NormalizedAxes::from_axes(ax);
    let mut segs = n.rule_segments();
    segs[10] = n.deck_exhaustion_key_segment();
    format!("{}|{target_seg}", segs.join("|"))
}

#[must_use]
pub fn format_opt_config_key(ax: &RulesetAxes) -> String {
    full_key(ax, "opt")
}

/// Parses a canonical 25-segment `|`-delimited config key into normalized `RulesetAxes`.
#[must_use]
pub fn parse_config_key_axes(key: &str) -> Option<RulesetAxes> {
    let p: Vec<&str> = key.split('|').collect();
    NormalizedAxes::from_key_segments(&p).map(|n| n.into_key_ruleset_axes())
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
    NormalizedAxes::from_key_segments(&p)
        .map(|n| n.into_key_ruleset_axes())
        .ok_or_else(|| "failed to normalize validated config key".to_owned())
}

#[must_use]
pub fn format_decoupled_label(ax: &RulesetAxes, board: BoardId, targets_by_p: &[i16; 7]) -> String {
    let n = NormalizedAxes::from_axes(ax);
    let mut extras = String::new();
    if n.deck_exhaustion == "no-reshuffle-sd" {
        extras.push_str(" · no-reshuffle");
    }
    if n.power_use == "optional" {
        extras.push_str(" · opt-pwr");
    }
    if n.fresh_hex != "off" {
        let _ = write!(extras, " · fh:{}", n.fresh_hex);
    }
    if n.goal_swap != "blind-top" {
        let _ = write!(extras, " · gs:{}", n.goal_swap);
    }
    if n.market_mode != "blind-deck" {
        let _ = write!(extras, " · mkt:{}", n.market_mode);
    }
    if n.chapters_mode != "off" {
        let _ = write!(extras, " · ch:{}", n.chapters_mode);
    }
    if n.side_hustle_mode != "off" {
        let _ = write!(extras, " · sh:{}", n.side_hustle_mode);
    }
    if n.greed_reinvention == "on" {
        extras.push_str(" · greed+");
    }
    if n.last_lap_finale == "on" {
        extras.push_str(" · last-lap");
    }
    if n.mid_stride_play == "on" {
        extras.push_str(" · mid-stride");
    }
    if n.creativity_mode != "board-only" {
        extras.push_str(" · creat:mkt");
    }
    if n.faith_mode != "own-goal-only" {
        extras.push_str(" · faith:tbl");
    }
    if n.two_player_mode != "standard" {
        let _ = write!(extras, " · 2p:{}", n.two_player_mode);
    }
    let kh_part = if ax.know_how_override.is_empty() {
        String::new()
    } else {
        format!("({})", ax.know_how_override)
    };
    format!(
        "{} · {} · {} · {} · {} · {} · {}:{}{kh_part} · {}{extras} · T*:{}/{}/{}/{}",
        board.label(),
        n.turn_order,
        n.hazards,
        n.void_rule,
        n.hazard_move,
        n.luck,
        n.sanctuary_slot,
        n.sanctuary_mode,
        n.command,
        targets_by_p[2],
        targets_by_p[3],
        targets_by_p[4],
        targets_by_p[5],
    )
}

#[cfg(test)]
mod tests {
    use super::{is_zero_void_hazard, resolve_auto_targets};

    #[test]
    fn resolve_auto_targets_and_zero_void_hazard_normalize_aliases() {
        assert_eq!(
            resolve_auto_targets("move-then-play", "canon", 0),
            resolve_auto_targets("move-first", "canonical", 0)
        );
        assert_eq!(
            resolve_auto_targets("choice-per-turn", "phys0", 1),
            resolve_auto_targets("choice", "physical-only", 1)
        );
        assert!(is_zero_void_hazard("canon"));
        assert!(is_zero_void_hazard("canonical"));
        assert!(is_zero_void_hazard("mismatch-only"));
        assert!(!is_zero_void_hazard("phys0"));
        assert!(!is_zero_void_hazard("physical-only"));
    }
}
