use super::types::BoardId;
use lablife_audience::{RulesetAxes, count_rules_weight, try_build_ruleset_from_axes};
use lablife_core::AxisId;
use std::fmt::Write as _;

/// Canonical baked `v13` baseline target (`turn_order=choice`, `hazards=physical-only`: `0/-1/-1`).
#[must_use]
pub const fn baseline_target_points(player_count: usize) -> i16 {
    let base: i16 = match player_count {
        2 => 14,
        3 => 13,
        4 => 12,
        5 => 11,
        _ => 9,
    };
    // +1 (choice turn order) + 2 (zero mismatch penalty).
    base + 3
}

#[must_use]
pub fn effective_fresh_hex(fh: &str) -> &'static str {
    AxisId::FreshHex.normalize_or_default(fh)
}

#[must_use]
pub fn effective_goal_swap(gs: &str) -> &'static str {
    AxisId::GoalSwap.normalize_or_default(gs)
}

#[must_use]
pub fn effective_philosophy_mode(slot: &str, ph: &str) -> &'static str {
    if slot == "philosophy" {
        "sanctuary"
    } else {
        match AxisId::Philosophy.normalize_sweep_option(ph) {
            Some(v) => v,
            None => AxisId::Philosophy.rules_default(),
        }
    }
}

#[must_use]
pub fn effective_luck_mode(slot: &str, lk: &str) -> &'static str {
    if slot == "luck" {
        "sanctuary"
    } else {
        match AxisId::Luck.normalize_sweep_option(lk) {
            Some(v) => v,
            None => AxisId::Luck.rules_default(),
        }
    }
}

#[must_use]
pub fn effective_sanctuary_mode(slot: &str, sm: &str) -> &'static str {
    if slot == "none" {
        "none"
    } else {
        match AxisId::SanctuaryMode.normalize_sweep_option(sm) {
            Some(v) => v,
            None => AxisId::SanctuaryMode.rules_default(),
        }
    }
}

#[must_use]
pub fn effective_stealth_mode(st: &str) -> &'static str {
    AxisId::Stealth.normalize_or_default(st)
}

#[must_use]
pub fn effective_charm_mode(ca: &str) -> &'static str {
    AxisId::Charm.normalize_or_default(ca)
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

/// Zero-allocation borrowed view of all 14 canonical `v13` ruleset axes (`AxisId::ALL` order).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalizedAxes<'a> {
    pub board: &'a str,
    pub hazard_move: &'a str,
    pub fresh_hex: &'a str,
    pub goal_swap: &'a str,
    pub sanctuary_slot: &'a str,
    pub sanctuary_mode: &'a str,
    pub luck: &'a str,
    pub philosophy_mode: &'a str,
    pub command: &'a str,
    pub stealth_mode: &'a str,
    pub charm_mode: &'a str,
    pub chapters_mode: &'a str,
    pub side_hustle_mode: &'a str,
    pub greed_reinvention: &'a str,
}

impl<'a> NormalizedAxes<'a> {
    /// Normalizes all 14 axes from a borrowed `RulesetAxes` without heap allocations.
    #[must_use]
    pub fn from_axes(ax: &'a RulesetAxes) -> Self {
        let slot = ax.sanctuary_slot.as_str();
        Self {
            board: ax.board.as_str(),
            hazard_move: ax.hazard_move.as_str(),
            fresh_hex: effective_fresh_hex(&ax.fresh_hex),
            goal_swap: effective_goal_swap(&ax.goal_swap),
            sanctuary_slot: slot,
            sanctuary_mode: effective_sanctuary_mode(slot, &ax.sanctuary_mode),
            luck: effective_luck_mode(slot, &ax.luck),
            philosophy_mode: effective_philosophy_mode(slot, &ax.philosophy_mode),
            command: ax.command.as_str(),
            stealth_mode: effective_stealth_mode(&ax.stealth_mode),
            charm_mode: effective_charm_mode(&ax.charm_mode),
            chapters_mode: effective_chapters_mode(&ax.chapters_mode),
            side_hustle_mode: effective_side_hustle_mode(&ax.side_hustle_mode),
            greed_reinvention: effective_greed_reinvention(&ax.greed_reinvention),
        }
    }

    fn from_key_segments(p: &[&'a str]) -> Option<Self> {
        if p.len() != 15 {
            return None;
        }
        let slot = p[4];
        Some(Self {
            board: p[0],
            hazard_move: p[1],
            fresh_hex: effective_fresh_hex(p[2]),
            goal_swap: effective_goal_swap(p[3]),
            sanctuary_slot: slot,
            sanctuary_mode: effective_sanctuary_mode(slot, p[5]),
            luck: effective_luck_mode(slot, p[6]),
            philosophy_mode: effective_philosophy_mode(slot, p[7]),
            command: p[8],
            stealth_mode: effective_stealth_mode(p[9]),
            charm_mode: effective_charm_mode(p[10]),
            chapters_mode: effective_chapters_mode(p[11]),
            side_hustle_mode: effective_side_hustle_mode(p[12]),
            greed_reinvention: effective_greed_reinvention(p[13]),
        })
    }

    /// Materializes a canonicalized owned `RulesetAxes` with recomputed `rules_weight`.
    #[must_use]
    pub fn to_canonical_ruleset_axes(&self) -> RulesetAxes {
        self.into_key_ruleset_axes()
    }

    /// Materializes an owned `RulesetAxes` matching `parse_config_key_axes`.
    #[must_use]
    #[allow(clippy::wrong_self_convention)]
    pub fn into_key_ruleset_axes(&self) -> RulesetAxes {
        let mut axes = RulesetAxes {
            board: self.board.to_owned(),
            hazard_move: self.hazard_move.to_owned(),
            fresh_hex: self.fresh_hex.to_owned(),
            goal_swap: self.goal_swap.to_owned(),
            sanctuary_slot: self.sanctuary_slot.to_owned(),
            sanctuary_mode: self.sanctuary_mode.to_owned(),
            luck: self.luck.to_owned(),
            philosophy_mode: self.philosophy_mode.to_owned(),
            command: self.command.to_owned(),
            stealth_mode: self.stealth_mode.to_owned(),
            charm_mode: self.charm_mode.to_owned(),
            chapters_mode: self.chapters_mode.to_owned(),
            side_hustle_mode: self.side_hustle_mode.to_owned(),
            greed_reinvention: self.greed_reinvention.to_owned(),
            rules_weight: 0,
            target_offset: 0,
        };
        axes.rules_weight = count_rules_weight(&axes);
        axes
    }

    /// Returns the canonical `slot|mode` composite key.
    #[must_use]
    pub fn sk_key(&self) -> String {
        format!("{}|{}", self.sanctuary_slot, self.sanctuary_mode)
    }

    /// Returns the canonical `luck|philosophy_mode|slot|mode` composite key.
    #[must_use]
    pub fn combo_key(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.luck, self.philosophy_mode, self.sanctuary_slot, self.sanctuary_mode
        )
    }

    /// Reads any normalized axis value by its canonical `AxisId::sweep_key()` name.
    #[must_use]
    pub fn axis_value(&self, axis: &str) -> &'a str {
        match axis {
            "board" => self.board,
            "hazard_move" => self.hazard_move,
            "fresh_hex" => self.fresh_hex,
            "goal_swap" => self.goal_swap,
            "sanctuary_slot" => self.sanctuary_slot,
            "sanctuary_mode" => self.sanctuary_mode,
            "luck" => self.luck,
            "philosophy_mode" => self.philosophy_mode,
            "command" => self.command,
            "stealth_mode" => self.stealth_mode,
            "charm_mode" => self.charm_mode,
            "chapters_mode" => self.chapters_mode,
            "side_hustle_mode" => self.side_hustle_mode,
            "greed_reinvention" => self.greed_reinvention,
            _ => "",
        }
    }

    fn rule_segments(&self) -> [&'a str; 14] {
        [
            self.board,
            self.hazard_move,
            self.fresh_hex,
            self.goal_swap,
            self.sanctuary_slot,
            self.sanctuary_mode,
            self.luck,
            self.philosophy_mode,
            self.command,
            self.stealth_mode,
            self.charm_mode,
            self.chapters_mode,
            self.side_hustle_mode,
            self.greed_reinvention,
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
pub fn resolve_auto_targets(offset: i16) -> [i16; 7] {
    let max_t = if offset > 0 { 34 } else { 20 };
    let mut out = [0i16; 7];
    for (p, slot) in out.iter_mut().enumerate().skip(2) {
        let vel_adj: i16 = if p == 6 { 3 } else { 2 };
        let base_t = (baseline_target_points(p) + vel_adj).clamp(7, 24);
        *slot = (base_t + offset).clamp(7, max_t);
    }
    out
}

/// Formats the canonical 15-segment `|`-delimited config key (14 normalized ruleset axes + `target_seg`).
#[must_use]
pub fn full_key(ax: &RulesetAxes, target_seg: &str) -> String {
    format!("{}|{target_seg}", rule_only_key(ax))
}

#[must_use]
pub fn format_opt_config_key(ax: &RulesetAxes) -> String {
    full_key(ax, "opt")
}

/// Parses a canonical 15-segment `|`-delimited config key into normalized `RulesetAxes`.
#[must_use]
pub fn parse_config_key_axes(key: &str) -> Option<RulesetAxes> {
    let p: Vec<&str> = key.split('|').collect();
    NormalizedAxes::from_key_segments(&p).map(|n| n.into_key_ruleset_axes())
}

/// Strictly parses a 15-segment `|`-delimited config key without silently coercing invalid or
/// incoherent axis values into defaults, validating the raw segments via `try_build_ruleset_from_axes`.
pub fn parse_config_key_axes_strict(key: &str) -> Result<RulesetAxes, String> {
    let p: Vec<&str> = key.split('|').collect();
    if p.len() != 15 {
        return Err(format!("expected 15 key segments, got {}", p.len()));
    }
    let raw = RulesetAxes {
        board: p[0].to_owned(),
        hazard_move: p[1].to_owned(),
        fresh_hex: p[2].to_owned(),
        goal_swap: p[3].to_owned(),
        sanctuary_slot: p[4].to_owned(),
        sanctuary_mode: p[5].to_owned(),
        luck: p[6].to_owned(),
        philosophy_mode: p[7].to_owned(),
        command: p[8].to_owned(),
        stealth_mode: p[9].to_owned(),
        charm_mode: p[10].to_owned(),
        chapters_mode: p[11].to_owned(),
        side_hustle_mode: p[12].to_owned(),
        greed_reinvention: p[13].to_owned(),
        rules_weight: 0,
        target_offset: 0,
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
    if n.fresh_hex != "off" {
        let _ = write!(extras, " · fh:{}", n.fresh_hex);
    }
    if n.goal_swap != "draw2-pick1" {
        let _ = write!(extras, " · gs:{}", n.goal_swap);
    }
    if n.stealth_mode != "white-only" {
        let _ = write!(extras, " · st:{}", n.stealth_mode);
    }
    if n.charm_mode != "flip-only" {
        let _ = write!(extras, " · ca:{}", n.charm_mode);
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
    format!(
        "{} · {} · lk:{} · ph:{} · {}:{} · {}{extras} · T*:{}/{}/{}/{}",
        board.label(),
        n.hazard_move,
        n.luck,
        n.philosophy_mode,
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
    use super::{full_key, parse_config_key_axes_strict, resolve_auto_targets};
    use lablife_audience::RulesetAxes;

    #[test]
    fn canonical_15_segment_key_roundtrips_strictly() {
        let ax = RulesetAxes::canonical_baseline();
        let key = full_key(&ax, "opt");
        assert_eq!(key.split('|').count(), 15);
        let parsed = parse_config_key_axes_strict(&key).expect("strict parse");
        assert_eq!(parsed.board, "open");
        assert_eq!(parsed.sanctuary_slot, "know-how");
        assert_eq!(parsed.philosophy_mode, "discard-blind-top");
        assert!(parse_config_key_axes_strict("bad|key").is_err());
        let targets = resolve_auto_targets(0);
        assert_eq!(targets[2], 19);
        assert_eq!(targets[5], 16);
    }
}
