use super::keys::{
    effective_chapters_mode, effective_creativity_mode, effective_deck_exhaustion,
    effective_faith_mode, effective_fresh_hex, effective_goal_swap, effective_greed_reinvention,
    effective_know_how, effective_last_lap_finale, effective_market_mode,
    effective_mid_stride_play, effective_move_steps, effective_power_use,
    effective_side_hustle_mode, effective_two_player_mode, full_key, is_zero_void_hazard,
    parse_config_key_axes,
};
use super::space_core::CartesianSpace;
use super::space_index::GridConfigChoices;
use super::types::{BoardId, GridConfig};
use lablife_audience::{RulesetAxes, try_build_ruleset_from_axes};
use lablife_core::Mulberry32;
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};

impl CartesianSpace {
    #[must_use]
    pub fn one_edit_neighbors(&self, cfg: &GridConfig) -> Vec<GridConfig> {
        let ax = &cfg.axes;
        let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
        let eff_mkt = effective_market_mode(&ax.market_mode);
        let eff_cr = effective_creativity_mode(eff_mkt, &ax.creativity_mode);
        let Some(&hv_idx) = self.hv_map.get(&(
            ax.hazards.clone(),
            ax.void_rule.clone(),
            eff_gs.to_owned(),
            eff_mkt.to_owned(),
            eff_cr.to_owned(),
        )) else {
            return Vec::new();
        };
        let combo_key = format!(
            "{}|{}|{}|{}",
            ax.luck,
            ax.sanctuary_slot,
            ax.sanctuary_mode,
            effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
        );
        let Some(&sk_idx) = self.sk_by_key.get(&combo_key) else {
            return Vec::new();
        };

        let base = GridConfigChoices {
            board: cfg.board,
            turn_order: &ax.turn_order,
            hv: &self.hazard_void_pairs[hv_idx],
            hazard_move: &ax.hazard_move,
            sk: &self.sk_combos[sk_idx],
            command: &ax.command,
            deck_exhaustion: effective_deck_exhaustion(&ax.deck_exhaustion),
            move_steps: effective_move_steps(&ax.move_steps),
            power_use: effective_power_use(&ax.power_use),
            fresh_hex: effective_fresh_hex(&ax.fresh_hex),
            chapters_mode: effective_chapters_mode(&ax.chapters_mode),
            side_hustle_mode: effective_side_hustle_mode(&ax.side_hustle_mode),
            greed_reinvention: effective_greed_reinvention(&ax.greed_reinvention),
            last_lap_finale: effective_last_lap_finale(&ax.last_lap_finale),
            mid_stride_play: effective_mid_stride_play(&ax.mid_stride_play),
            faith_mode: effective_faith_mode(&ax.faith_mode),
            two_player_mode: effective_two_player_mode(&ax.two_player_mode),
        };

        let mut seen = HashSet::new();
        seen.insert(cfg.key.clone());
        let mut out = Vec::new();
        let mut push = |ch: GridConfigChoices<'_>| {
            let c = self.make_config(&ch);
            if seen.insert(c.key.clone()) {
                out.push(c);
            }
        };

        for &bd in &self.boards {
            if bd != base.board {
                push(GridConfigChoices { board: bd, ..base });
            }
        }
        for to in &self.turns {
            if to != base.turn_order {
                push(GridConfigChoices {
                    turn_order: to,
                    ..base
                });
            }
        }
        for hv in &self.hazard_void_pairs {
            let diffs = u8::from(hv.hazards != base.hv.hazards)
                + u8::from(hv.void_rule != base.hv.void_rule)
                + u8::from(hv.goal_swap != base.hv.goal_swap)
                + u8::from(hv.market_mode != base.hv.market_mode)
                + u8::from(hv.creativity_mode != base.hv.creativity_mode);
            let coupled_void = hv.hazards == base.hv.hazards
                && hv.void_rule != base.hv.void_rule
                && hv.market_mode == base.hv.market_mode
                && hv.creativity_mode == base.hv.creativity_mode;
            let coupled_mkt = hv.hazards == base.hv.hazards
                && hv.void_rule == base.hv.void_rule
                && hv.market_mode != base.hv.market_mode
                && diffs <= 2;
            if diffs == 1 || coupled_void || coupled_mkt {
                push(GridConfigChoices { hv, ..base });
            }
        }
        for hm in &self.hmoves {
            if hm != base.hazard_move {
                push(GridConfigChoices {
                    hazard_move: hm,
                    ..base
                });
            }
        }
        for sk in &self.sk_combos {
            let same_luck = sk.luck == base.sk.luck;
            let same_sk = sk.sk_key == base.sk.sk_key;
            let switching_luck_sanc = (sk.slot == "luck") != (base.sk.slot == "luck")
                && (sk.mode == base.sk.mode || sk.slot == "none" || base.sk.slot == "none");
            if (same_luck && !same_sk) || (!same_luck && same_sk) || switching_luck_sanc {
                push(GridConfigChoices { sk, ..base });
            }
        }
        for cmd in &self.cmds {
            if cmd != base.command {
                push(GridConfigChoices {
                    command: cmd,
                    ..base
                });
            }
        }
        for dk in &self.decks {
            if dk != base.deck_exhaustion {
                push(GridConfigChoices {
                    deck_exhaustion: dk,
                    ..base
                });
            }
        }
        for ms in &self.move_steps {
            if ms != base.move_steps {
                push(GridConfigChoices {
                    move_steps: ms,
                    ..base
                });
            }
        }
        for pu in &self.power_uses {
            if pu != base.power_use {
                push(GridConfigChoices {
                    power_use: pu,
                    ..base
                });
            }
        }
        for fh in &self.fresh_hexes {
            if fh != base.fresh_hex {
                push(GridConfigChoices {
                    fresh_hex: fh,
                    ..base
                });
            }
        }
        for ch in &self.chapters_modes {
            if ch != base.chapters_mode {
                push(GridConfigChoices {
                    chapters_mode: ch,
                    ..base
                });
            }
        }
        for sh in &self.side_hustle_modes {
            if sh != base.side_hustle_mode {
                push(GridConfigChoices {
                    side_hustle_mode: sh,
                    ..base
                });
            }
        }
        for gr in &self.greed_reinventions {
            if gr != base.greed_reinvention {
                push(GridConfigChoices {
                    greed_reinvention: gr,
                    ..base
                });
            }
        }
        for ll in &self.last_lap_finales {
            if ll != base.last_lap_finale {
                push(GridConfigChoices {
                    last_lap_finale: ll,
                    ..base
                });
            }
        }
        for mid in &self.mid_stride_plays {
            if mid != base.mid_stride_play {
                push(GridConfigChoices {
                    mid_stride_play: mid,
                    ..base
                });
            }
        }
        for fa in &self.faith_modes {
            if fa != base.faith_mode {
                push(GridConfigChoices {
                    faith_mode: fa,
                    ..base
                });
            }
        }
        for tp in &self.two_player_modes {
            if tp != base.two_player_mode {
                push(GridConfigChoices {
                    two_player_mode: tp,
                    ..base
                });
            }
        }
        out
    }

    pub fn sample_unmeasured(
        &self,
        board: BoardId,
        exclude_keys: &HashSet<String>,
        rng: &mut Mulberry32,
    ) -> Option<GridConfig> {
        let n = self.per_board_total;
        if n == 0 {
            return None;
        }
        for _ in 0..32 {
            let idx = (rng.next_f64() * (n as f64)) as usize % n;
            let cfg = self.decode_index(board, idx);
            if !exclude_keys.contains(&cfg.key) {
                return Some(cfg);
            }
        }
        let start = (rng.next_f64() * (n as f64)) as usize % n;
        let max_scan = n.min(4096);
        for step in 0..max_scan {
            let idx = (start + step * self.coprime_stride) % n;
            let cfg = self.decode_index(board, idx);
            if !exclude_keys.contains(&cfg.key) {
                return Some(cfg);
            }
        }
        None
    }
}

fn sweep_axis_list(sweep: Option<&Value>, axis: &str, fallback: &[&str]) -> Vec<String> {
    if let Some(arr) = sweep
        .and_then(|s| s.get("axes"))
        .and_then(|a| a.get(axis))
        .and_then(Value::as_array)
    {
        let vals: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect();
        if !vals.is_empty() {
            return vals;
        }
    }
    fallback.iter().map(|s| (*s).to_owned()).collect()
}

type AxisMutator = (&'static str, &'static [&'static str], fn(&mut RulesetAxes, String));

/// Enumerates all coherent 1-edit active-sweep neighbors of `focus_key`.
#[must_use]
pub fn enumerate_active_one_edit_keys(
    focus_key: &str,
    active_sweep: Option<&Value>,
) -> Vec<String> {
    let Some(base) = parse_config_key_axes(focus_key) else {
        return Vec::new();
    };
    let suffix = focus_key.rsplit('|').next().unwrap_or("opt");
    let mut out = BTreeSet::new();
    let require_coherent = active_sweep
        .and_then(|s| s.get("constraints"))
        .and_then(|c| c.get("requireCoherent"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mut try_push = |a: RulesetAxes| {
        if require_coherent
            && a.void_rule == "optional-swap"
            && is_zero_void_hazard(&a.hazards)
        {
            return;
        }
        if try_build_ruleset_from_axes(&a).is_ok() {
            out.insert(full_key(&a, suffix));
        }
    };

    let axes_single: &[AxisMutator] = &[
        ("board", &["open", "pm9"], |a, v| a.board = v),
        ("turn_order", &["move-first", "choice"], |a, v| a.turn_order = v),
        (
            "hazards",
            &["physical-only", "mismatch-only", "canonical", "all-three"],
            |a, v| a.hazards = v,
        ),
        ("void_rule", &["auto-replace", "optional-swap"], |a, v| a.void_rule = v),
        (
            "hazard_move",
            &["stop", "ricochet", "ricochet-walls-stop-void"],
            |a, v| a.hazard_move = v,
        ),
        ("command", &["canon3", "canon5", "hijack3"], |a, v| a.command = v),
        ("power_use", &["mandatory", "optional"], |a, v| a.power_use = v),
        (
            "fresh_hex",
            &["off", "once-per-turn", "exclude-turn-start"],
            |a, v| a.fresh_hex = v,
        ),
        ("goal_swap", &["blind-top", "draw2-pick1", "crossroads3"], |a, v| a.goal_swap = v),
        (
            "chapters_mode",
            &["off", "midlife-50", "three-act-33-66"],
            |a, v| effective_chapters_mode(&v).clone_into(&mut a.chapters_mode),
        ),
        (
            "side_hustle_mode",
            &["off", "luck-only", "know-how-only", "greed-only"],
            |a, v| effective_side_hustle_mode(&v).clone_into(&mut a.side_hustle_mode),
        ),
        ("greed_reinvention", &["off", "on"], |a, v| {
            effective_greed_reinvention(&v).clone_into(&mut a.greed_reinvention);
        }),
        ("last_lap_finale", &["off", "on"], |a, v| {
            effective_last_lap_finale(&v).clone_into(&mut a.last_lap_finale);
        }),
        ("mid_stride_play", &["off", "on"], |a, v| {
            effective_mid_stride_play(&v).clone_into(&mut a.mid_stride_play);
        }),
        ("creativity_mode", &["board-only", "board-or-market"], |a, v| {
            a.creativity_mode = v;
        }),
        ("faith_mode", &["own-goal-only", "table-goal-fallback"], |a, v| {
            effective_faith_mode(&v).clone_into(&mut a.faith_mode);
        }),
        (
            "two_player_mode",
            &["standard", "twin-explorers-min", "twin-explorers-sum"],
            |a, v| effective_two_player_mode(&v).clone_into(&mut a.two_player_mode),
        ),
    ];
    for &(axis, fb, set_fn) in axes_single {
        for v in sweep_axis_list(active_sweep, axis, fb) {
            let mut a = base.clone();
            set_fn(&mut a, v);
            try_push(a);
        }
    }
    for v in sweep_axis_list(active_sweep, "deck_exhaustion", &["", "no-reshuffle-sd"]) {
        let mut a = base.clone();
        if effective_deck_exhaustion(&v) == "no-reshuffle-sd" {
            "no-reshuffle-sd".clone_into(&mut a.deck_exhaustion);
        } else {
            a.deck_exhaustion.clear();
        }
        try_push(a);
    }
    let goal_swap_list = sweep_axis_list(
        active_sweep,
        "goal_swap",
        &["blind-top", "draw2-pick1", "crossroads3"],
    );
    let fallback_mkt_gs = goal_swap_list
        .iter()
        .find(|s| s.as_str() != "crossroads3")
        .map_or("blind-top", String::as_str);
    for v in sweep_axis_list(active_sweep, "market_mode", &["blind-deck", "open-2", "open-3"]) {
        let mut a = base.clone();
        let eff = effective_market_mode(&v);
        if eff == "blind-deck" {
            "board-only".clone_into(&mut a.creativity_mode);
        } else if a.goal_swap == "crossroads3" {
            fallback_mkt_gs.clone_into(&mut a.goal_swap);
        }
        eff.clone_into(&mut a.market_mode);
        try_push(a);
    }

    let kh_list = sweep_axis_list(
        active_sweep,
        "know_how_override",
        &["remove-only", "remove-and-draw"],
    );
    let default_kh = kh_list
        .first()
        .map_or("remove-only", String::as_str);
    if base.sanctuary_slot != "know-how" {
        for kh in &kh_list {
            let mut a = base.clone();
            effective_know_how(&a.sanctuary_slot, kh).clone_into(&mut a.know_how_override);
            try_push(a);
        }
    }

    let luck_list = sweep_axis_list(
        active_sweep,
        "luck",
        &["replace-hand", "draw2-keep3", "draw3-keep3", "top-deck-power"],
    );
    for v in &luck_list {
        if v != "sanctuary" {
            let mut a = base.clone();
            a.luck.clone_from(v);
            try_push(a);
        }
    }

    let slots = sweep_axis_list(
        active_sweep,
        "sanctuary_slot",
        &["none", "know-how", "luck", "deviance"],
    );
    let modes = sweep_axis_list(
        active_sweep,
        "sanctuary_mode",
        &["perim-only", "self-only", "self-and-perim", "self-or-perim"],
    );
    let default_luck = luck_list
        .iter()
        .find(|s| s.as_str() != "sanctuary")
        .map_or("draw2-keep3", String::as_str);
    for slot in &slots {
        if slot == "none" {
            let mut a = base.clone();
            "none".clone_into(&mut a.sanctuary_slot);
            "none".clone_into(&mut a.sanctuary_mode);
            if a.luck == "sanctuary" {
                default_luck.clone_into(&mut a.luck);
            }
            let raw_kh = if a.know_how_override.is_empty() {
                default_kh
            } else {
                &a.know_how_override
            };
            effective_know_how("none", raw_kh).clone_into(&mut a.know_how_override);
            try_push(a);
        } else {
            for mode in &modes {
                if mode == "none" {
                    continue;
                }
                let mut a = base.clone();
                a.sanctuary_slot.clone_from(slot);
                a.sanctuary_mode.clone_from(mode);
                if slot == "luck" {
                    "sanctuary".clone_into(&mut a.luck);
                } else if a.luck == "sanctuary" {
                    default_luck.clone_into(&mut a.luck);
                }
                let raw_kh = if slot != "know-how" && a.know_how_override.is_empty() {
                    default_kh
                } else {
                    &a.know_how_override
                };
                effective_know_how(slot, raw_kh).clone_into(&mut a.know_how_override);
                try_push(a);
            }
        }
    }

    out.remove(focus_key);
    out.into_iter().collect()
}
