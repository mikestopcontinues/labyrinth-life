use super::keys::{
    NormalizedAxes, effective_chapters_mode, effective_charm_mode, effective_fresh_hex,
    effective_goal_swap, effective_greed_reinvention, effective_luck_mode,
    effective_philosophy_mode, effective_sanctuary_mode, effective_side_hustle_mode,
    effective_stealth_mode, full_key, parse_config_key_axes,
};
use super::space_core::{AXIS_SK, CartesianSpace};
use super::space_index::GridConfigChoices;
use super::types::{BoardId, GridConfig};
use lablife_audience::{RulesetAxes, try_build_ruleset_from_axes};
use lablife_core::Mulberry32;
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};

impl CartesianSpace {
    #[must_use]
    pub fn one_edit_neighbors(&self, cfg: &GridConfig) -> Vec<GridConfig> {
        let n = NormalizedAxes::from_axes(&cfg.axes);
        let Some(sk_idx) = self.factor_space.lookup_level(AXIS_SK, &n.combo_key()) else {
            return Vec::new();
        };

        let base = GridConfigChoices {
            board: cfg.board,
            hazard_move: n.hazard_move,
            fresh_hex: n.fresh_hex,
            goal_swap: n.goal_swap,
            sk: &self.sk_combos[sk_idx],
            command: n.command,
            stealth_mode: n.stealth_mode,
            charm_mode: n.charm_mode,
            chapters_mode: n.chapters_mode,
            side_hustle_mode: n.side_hustle_mode,
            greed_reinvention: n.greed_reinvention,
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
        for hm in &self.hmoves {
            if hm != base.hazard_move {
                push(GridConfigChoices {
                    hazard_move: hm,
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
        for gs in &self.goal_swaps {
            if gs != base.goal_swap {
                push(GridConfigChoices {
                    goal_swap: gs,
                    ..base
                });
            }
        }
        for sk in &self.sk_combos {
            let same_luck = sk.luck == base.sk.luck;
            let same_phil = sk.philosophy == base.sk.philosophy;
            let same_sk = sk.sk_key == base.sk.sk_key;
            let single_orth_edit =
                (usize::from(!same_luck) + usize::from(!same_phil) + usize::from(!same_sk)) == 1;
            let switching_slot = sk.slot != base.sk.slot
                && (sk.mode == base.sk.mode || sk.slot == "none" || base.sk.slot == "none");
            if single_orth_edit || switching_slot {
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
        for st in &self.stealth_modes {
            if st != base.stealth_mode {
                push(GridConfigChoices {
                    stealth_mode: st,
                    ..base
                });
            }
        }
        for ca in &self.charm_modes {
            if ca != base.charm_mode {
                push(GridConfigChoices {
                    charm_mode: ca,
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
        let n_u128 = n as u128;
        let stride_u128 = self.coprime_stride as u128;
        let start_u128 = start as u128;
        for step in 0..max_scan {
            let idx = ((start_u128 + (step as u128) * stride_u128) % n_u128) as usize;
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

type AxisMutator = (
    &'static str,
    &'static [&'static str],
    fn(&mut RulesetAxes, String),
);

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
    let mut try_push = |a: RulesetAxes| {
        if try_build_ruleset_from_axes(&a).is_ok() {
            out.insert(full_key(&a, suffix));
        }
    };

    let axes_single: &[AxisMutator] = &[
        ("board", &["open", "pm18"], |a, v| a.board = v),
        ("hazard_move", &["stop", "ricochet"], |a, v| {
            a.hazard_move = v;
        }),
        ("fresh_hex", &["off", "once-per-turn"], |a, v| {
            effective_fresh_hex(&v).clone_into(&mut a.fresh_hex);
        }),
        (
            "goal_swap",
            &["blind-top", "draw2-pick1", "draw1-pick-hand"],
            |a, v| effective_goal_swap(&v).clone_into(&mut a.goal_swap),
        ),
        ("command", &["canon5", "canon3", "hijack3"], |a, v| {
            a.command = v;
        }),
        (
            "stealth_mode",
            &[
                "white-only",
                "white-or-same-card",
                "same-card-only",
                "local-teleport",
            ],
            |a, v| effective_stealth_mode(&v).clone_into(&mut a.stealth_mode),
        ),
        (
            "charm_mode",
            &["flip-only", "peek-and-swap", "flip-and-peek"],
            |a, v| effective_charm_mode(&v).clone_into(&mut a.charm_mode),
        ),
        (
            "chapters_mode",
            &["off", "midlife-50", "late-twist-66", "three-act-33-66"],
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
    ];
    for &(axis, fb, set_fn) in axes_single {
        for v in sweep_axis_list(active_sweep, axis, fb) {
            let mut a = base.clone();
            set_fn(&mut a, v);
            try_push(a);
        }
    }

    let luck_list = sweep_axis_list(
        active_sweep,
        "luck",
        &["draw3-keep3", "draw2-keep3", "replace-hand"],
    );
    let phil_list = sweep_axis_list(
        active_sweep,
        "philosophy_mode",
        &[
            "discard-blind-top",
            "discard-draw2-pick1",
            "discard-draw1-hand",
            "keep-goal-hand",
        ],
    );
    let default_luck = luck_list
        .iter()
        .find(|s| s.as_str() != "sanctuary")
        .map_or("draw3-keep3", String::as_str);
    let default_phil = phil_list
        .iter()
        .find(|s| s.as_str() != "sanctuary")
        .map_or("discard-blind-top", String::as_str);

    if base.sanctuary_slot != "luck" {
        for v in &luck_list {
            if v != "sanctuary" {
                let mut a = base.clone();
                effective_luck_mode(&a.sanctuary_slot, v).clone_into(&mut a.luck);
                try_push(a);
            }
        }
    }
    if base.sanctuary_slot != "philosophy" {
        for v in &phil_list {
            if v != "sanctuary" {
                let mut a = base.clone();
                effective_philosophy_mode(&a.sanctuary_slot, v).clone_into(&mut a.philosophy_mode);
                try_push(a);
            }
        }
    }

    let slots = sweep_axis_list(
        active_sweep,
        "sanctuary_slot",
        &["none", "know-how", "luck", "philosophy"],
    );
    let modes = sweep_axis_list(
        active_sweep,
        "sanctuary_mode",
        &[
            "self-or-perim",
            "self-and-perim",
            "card-only",
            "self-or-card",
            "self-and-card",
        ],
    );
    for slot in &slots {
        if slot == "none" {
            let mut a = base.clone();
            "none".clone_into(&mut a.sanctuary_slot);
            "none".clone_into(&mut a.sanctuary_mode);
            if a.luck == "sanctuary" {
                default_luck.clone_into(&mut a.luck);
            }
            if a.philosophy_mode == "sanctuary" {
                default_phil.clone_into(&mut a.philosophy_mode);
            }
            try_push(a);
        } else {
            for mode in &modes {
                if mode == "none" {
                    continue;
                }
                let mut a = base.clone();
                a.sanctuary_slot.clone_from(slot);
                effective_sanctuary_mode(slot, mode).clone_into(&mut a.sanctuary_mode);
                if slot == "luck" {
                    "sanctuary".clone_into(&mut a.luck);
                    if a.philosophy_mode == "sanctuary" {
                        default_phil.clone_into(&mut a.philosophy_mode);
                    }
                } else if slot == "philosophy" {
                    "sanctuary".clone_into(&mut a.philosophy_mode);
                    if a.luck == "sanctuary" {
                        default_luck.clone_into(&mut a.luck);
                    }
                } else {
                    if a.luck == "sanctuary" {
                        default_luck.clone_into(&mut a.luck);
                    }
                    if a.philosophy_mode == "sanctuary" {
                        default_phil.clone_into(&mut a.philosophy_mode);
                    }
                }
                try_push(a);
            }
        }
    }

    out.remove(focus_key);
    out.into_iter().collect()
}
