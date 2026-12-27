use super::features::build_feature_plan_spec;
use super::keys::{
    effective_deck_exhaustion, effective_fresh_hex, effective_goal_swap, effective_know_how,
    effective_power_use, is_zero_void_hazard,
};
use super::types::{
    BoardId, FeaturePlanSpec, HazardVoidPair, SkCombo, SweepConfig, TargetRangeConfig,
};
use std::collections::{HashMap, HashSet};


fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn pick_coprime_stride(n: usize) -> usize {
    if n <= 2 {
        return 1;
    }
    let mut s = ((n as f64 * 0.618_033_988_75) as usize).max(1) | 1;
    while s < n && gcd(s, n) != 1 {
        s += 2;
    }
    if s < n { s } else { 1 }
}

pub(super) fn dedup_strings(xs: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(xs.len());
    for s in xs {
        if seen.insert(s.clone()) {
            out.push(s.clone());
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct CartesianSpace {
    pub sweep_cfg: SweepConfig,
    pub boards: Vec<BoardId>,
    pub turns: Vec<String>,
    pub hazard_void_pairs: Vec<HazardVoidPair>,
    pub hmoves: Vec<String>,
    pub lucks: Vec<String>,
    pub sk_combos: Vec<SkCombo>,
    pub cmds: Vec<String>,
    pub decks: Vec<String>,
    pub move_steps: Vec<String>,
    pub power_uses: Vec<String>,
    pub fresh_hexes: Vec<String>,
    pub target_range: TargetRangeConfig,
    pub feature_plan: FeaturePlanSpec,
    pub per_board_total: usize,
    pub total_configs: usize,

    pub(super) board_set: HashSet<BoardId>,
    pub(super) turn_set: HashSet<String>,
    pub(super) hv_map: HashMap<(String, String, String), usize>,
    pub(super) hm_set: HashSet<String>,
    pub(super) luck_set: HashSet<String>,
    pub(super) sk_by_key: HashMap<String, usize>,
    pub(super) cmd_set: HashSet<String>,
    pub(super) deck_set: HashSet<String>,
    pub(super) ms_set: HashSet<String>,
    pub(super) pu_set: HashSet<String>,
    pub(super) fh_set: HashSet<String>,
    pub(super) coprime_stride: usize,
}

impl CartesianSpace {
    pub fn from_sweep_config(sweep_cfg: SweepConfig) -> Result<Self, String> {
        let mut boards = Vec::new();
        let mut board_set = HashSet::new();
        for b in &sweep_cfg.axes.board {
            let bid = BoardId::from_str_opt(b).ok_or_else(|| format!("unknown board: {b}"))?;
            if board_set.insert(bid) {
                boards.push(bid);
            }
        }
        if boards.is_empty() {
            return Err("SweepConfig must include at least 1 board".to_owned());
        }

        let turns = dedup_strings(&sweep_cfg.axes.turn_order);
        let hmoves = dedup_strings(&sweep_cfg.axes.hazard_move);
        let lucks = dedup_strings(&sweep_cfg.axes.luck);
        let cmds = dedup_strings(&sweep_cfg.axes.command);
        let decks: Vec<String> = dedup_strings(
            &sweep_cfg
                .axes
                .deck_exhaustion
                .iter()
                .map(|d| effective_deck_exhaustion(d).to_owned())
                .collect::<Vec<_>>(),
        );
        if turns.is_empty()
            || hmoves.is_empty()
            || lucks.is_empty()
            || cmds.is_empty()
            || decks.is_empty()
        {
            return Err("SweepConfig has an empty required axis".to_owned());
        }

        // Fail closed at the config boundary: validate every axis string upfront so an invalid
        // Sweep Designer edit is cleanly rejected by `maybe_reload` instead of panicking downstream!
        for t in &turns {
            if !matches!(t.as_str(), "move-first" | "play-then-move" | "choice") {
                return Err(format!("unknown turn_order: {t}"));
            }
        }
        for h in &hmoves {
            if !matches!(h.as_str(), "ricochet" | "ricochet-walls-stop-void" | "stop") {
                return Err(format!("unknown hazard_move: {h}"));
            }
        }
        for l in &lucks {
            if !matches!(
                l.as_str(),
                "draw2-keep3" | "draw3-keep3" | "replace-hand" | "top-deck-power"
            ) {
                return Err(format!("unknown luck: {l}"));
            }
        }
        for c in &cmds {
            if !matches!(c.as_str(), "canon5" | "canon3" | "pos3" | "pos5" | "hijack3") {
                return Err(format!("unknown command: {c}"));
            }
        }
        for d in &sweep_cfg.axes.deck_exhaustion {
            if !matches!(d.as_str(), "" | "reshuffle" | "reshuffle-sd" | "no-reshuffle-sd") {
                return Err(format!("unknown deck_exhaustion: {d}"));
            }
        }
        let move_steps: Vec<String> = if sweep_cfg.axes.move_steps.is_empty() {
            vec!["5".to_owned()]
        } else {
            for s in &sweep_cfg.axes.move_steps {
                if !matches!(s.as_str(), "" | "5") {
                    return Err(format!("unknown move_steps: {s}"));
                }
            }
            vec!["5".to_owned()]
        };
        let power_uses: Vec<String> = if sweep_cfg.axes.power_use.is_empty() {
            vec!["mandatory".to_owned()]
        } else {
            for s in &sweep_cfg.axes.power_use {
                if !matches!(s.as_str(), "" | "mandatory" | "optional") {
                    return Err(format!("unknown power_use: {s}"));
                }
            }
            dedup_strings(
                &sweep_cfg
                    .axes
                    .power_use
                    .iter()
                    .map(|s| effective_power_use(s).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        let fresh_hexes: Vec<String> = if sweep_cfg.axes.fresh_hex.is_empty() {
            vec!["off".to_owned()]
        } else {
            for s in &sweep_cfg.axes.fresh_hex {
                if !matches!(s.as_str(), "" | "off" | "once-per-turn" | "exclude-turn-start") {
                    return Err(format!("unknown fresh_hex: {s}"));
                }
            }
            dedup_strings(
                &sweep_cfg
                    .axes
                    .fresh_hex
                    .iter()
                    .map(|s| effective_fresh_hex(s).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        let goal_swap_list: Vec<String> = if sweep_cfg.axes.goal_swap.is_empty() {
            vec!["blind-top".to_owned()]
        } else {
            for s in &sweep_cfg.axes.goal_swap {
                if !matches!(s.as_str(), "" | "blind-top" | "draw2-pick1" | "crossroads3") {
                    return Err(format!("unknown goal_swap: {s}"));
                }
            }
            dedup_strings(
                &sweep_cfg
                    .axes
                    .goal_swap
                    .iter()
                    .map(|s| effective_goal_swap("optional-swap", s).to_owned())
                    .collect::<Vec<_>>(),
            )
        };

        let target_range = sweep_cfg.target_range;
        if target_range.min < 3
            || target_range.max > 50
            || target_range.min > target_range.max
            || !(1..=10).contains(&target_range.coarse_step)
        {
            return Err(format!(
                "invalid targetRange: min={}, max={}, coarseStep={} (expected 3 <= min <= max <= 50, step 1..=10)",
                target_range.min, target_range.max, target_range.coarse_step
            ));
        }

        let mut hazard_void_pairs = Vec::new();
        let mut hv_map = HashMap::new();
        for hazards in dedup_strings(&sweep_cfg.axes.hazards) {
            if !matches!(
                hazards.as_str(),
                "canonical" | "all-three" | "mismatch-only" | "physical-only"
            ) {
                return Err(format!("unknown hazards: {hazards}"));
            }
            for void_rule in dedup_strings(&sweep_cfg.axes.void_rule) {
                if !matches!(void_rule.as_str(), "optional-swap" | "auto-replace") {
                    return Err(format!("unknown void_rule: {void_rule}"));
                }
                let coherent = !(void_rule == "optional-swap" && is_zero_void_hazard(&hazards));
                if sweep_cfg.constraints.require_coherent && !coherent {
                    continue;
                }
                let gs_choices: Vec<String> = if void_rule == "optional-swap" {
                    goal_swap_list.clone()
                } else {
                    vec!["blind-top".to_owned()]
                };
                for gs in gs_choices {
                    hv_map.insert(
                        (hazards.clone(), void_rule.clone(), gs.clone()),
                        hazard_void_pairs.len(),
                    );
                    hazard_void_pairs.push(HazardVoidPair {
                        hazards: hazards.clone(),
                        void_rule: void_rule.clone(),
                        goal_swap: gs,
                        coherent,
                    });
                }
            }
        }
        if hazard_void_pairs.is_empty() {
            return Err("SweepConfig produced 0 valid hazard/void combinations".to_owned());
        }

        let sm_list = if sweep_cfg.axes.sanctuary_mode.is_empty() {
            vec!["perim-only".to_owned()]
        } else {
            dedup_strings(&sweep_cfg.axes.sanctuary_mode)
        };
        let kh_list = if sweep_cfg.axes.know_how_override.is_empty() {
            vec!["remove-only".to_owned()]
        } else {
            dedup_strings(&sweep_cfg.axes.know_how_override)
        };
        for sm in &sm_list {
            if !matches!(
                sm.as_str(),
                "perim-only" | "perim-inhab" | "self-and-perim" | "self-only" | "self-or-perim"
            ) {
                return Err(format!("unknown sanctuary_mode: {sm}"));
            }
        }
        for kh in &kh_list {
            if !matches!(kh.as_str(), "" | "remove-only" | "remove-and-draw") {
                return Err(format!("unknown know_how_override: {kh}"));
            }
        }
        let sm_slug = |m: &str| match m {
            "perim-only" => "po",
            "perim-inhab" => "pi",
            "self-and-perim" => "sp",
            "self-only" => "so",
            _ => "sr",
        };
        let kh_slug = |k: &str| if k == "remove-only" { "ro" } else { "rd" };

        let mut sk_combos = Vec::new();
        let mut sk_by_key = HashMap::new();
        for slot in dedup_strings(&sweep_cfg.axes.sanctuary_slot) {
            if slot == "none" {
                for kh in &kh_list {
                    let sk_key = format!("none|none|{}", effective_know_how("none", kh));
                    sk_by_key.insert(sk_key.clone(), sk_combos.len());
                    sk_combos.push(SkCombo {
                        slot: "none".to_owned(),
                        mode: "none".to_owned(),
                        kh_ov: kh.clone(),
                        slug: format!("none-{}", kh_slug(kh)),
                        sk_key,
                    });
                }
            } else if slot == "know-how" {
                for sm in &sm_list {
                    let sk_key = format!("know-how|{sm}|");
                    sk_by_key.insert(sk_key.clone(), sk_combos.len());
                    sk_combos.push(SkCombo {
                        slot: "know-how".to_owned(),
                        mode: sm.clone(),
                        kh_ov: String::new(),
                        slug: format!("kh-{}", sm_slug(sm)),
                        sk_key,
                    });
                }
            } else if slot == "deviance" {
                for sm in &sm_list {
                    for kh in &kh_list {
                        let sk_key =
                            format!("deviance|{sm}|{}", effective_know_how("deviance", kh));
                        sk_by_key.insert(sk_key.clone(), sk_combos.len());
                        sk_combos.push(SkCombo {
                            slot: "deviance".to_owned(),
                            mode: sm.clone(),
                            kh_ov: kh.clone(),
                            slug: format!("dev-{}-{}", sm_slug(sm), kh_slug(kh)),
                            sk_key,
                        });
                    }
                }
            } else {
                return Err(format!("unknown sanctuary_slot: {slot}"));
            }
        }
        if sk_combos.is_empty() {
            return Err("SweepConfig produced 0 valid sanctuary combinations".to_owned());
        }

        let active_hazards = dedup_strings(
            &hazard_void_pairs
                .iter()
                .map(|p| p.hazards.clone())
                .collect::<Vec<_>>(),
        );
        let active_voids = dedup_strings(
            &hazard_void_pairs
                .iter()
                .map(|p| p.void_rule.clone())
                .collect::<Vec<_>>(),
        );
        let active_goal_swaps = dedup_strings(
            &hazard_void_pairs
                .iter()
                .map(|p| p.goal_swap.clone())
                .collect::<Vec<_>>(),
        );
        let active_slots =
            dedup_strings(&sk_combos.iter().map(|s| s.slot.clone()).collect::<Vec<_>>());

        let boards_s: Vec<String> = boards
            .iter()
            .skip(1)
            .map(|b| b.as_str().to_owned())
            .collect();
        let turns_s: Vec<String> = turns.iter().skip(1).cloned().collect();
        let hazards_s: Vec<String> = active_hazards.iter().skip(1).cloned().collect();
        let voids_s: Vec<String> = active_voids.iter().skip(1).cloned().collect();
        let hmoves_s: Vec<String> = hmoves.iter().skip(1).cloned().collect();
        let lucks_s: Vec<String> = lucks.iter().skip(1).cloned().collect();
        let sks_s: Vec<String> = sk_combos.iter().skip(1).map(|s| s.sk_key.clone()).collect();
        let cmds_s: Vec<String> = cmds.iter().skip(1).cloned().collect();
        let decks_s: Vec<String> = decks.iter().skip(1).cloned().collect();
        let ms_s: Vec<String> = move_steps.iter().skip(1).cloned().collect();
        let pu_s: Vec<String> = power_uses.iter().skip(1).cloned().collect();
        let fh_s: Vec<String> = fresh_hexes.iter().skip(1).cloned().collect();
        let gs_s: Vec<String> = active_goal_swaps.iter().skip(1).cloned().collect();

        let feature_plan = build_feature_plan_spec(
            &boards_s,
            &turns_s,
            &hazards_s,
            &voids_s,
            &hmoves_s,
            &lucks_s,
            &sks_s,
            &cmds_s,
            &decks_s,
            &ms_s,
            &pu_s,
            &fh_s,
            &gs_s,
            &active_slots.iter().skip(1).cloned().collect::<Vec<_>>(),
            target_range,
        );

        let per_board_total = turns.len()
            * hazard_void_pairs.len()
            * hmoves.len()
            * lucks.len()
            * sk_combos.len()
            * cmds.len()
            * decks.len()
            * move_steps.len()
            * power_uses.len()
            * fresh_hexes.len();
        let total_configs = per_board_total * boards.len();
        let coprime_stride = pick_coprime_stride(per_board_total);

        let turn_set = turns.iter().cloned().collect();
        let hm_set = hmoves.iter().cloned().collect();
        let luck_set = lucks.iter().cloned().collect();
        let cmd_set = cmds.iter().cloned().collect();
        let deck_set = decks.iter().cloned().collect();
        let ms_set = move_steps.iter().cloned().collect();
        let pu_set = power_uses.iter().cloned().collect();
        let fh_set = fresh_hexes.iter().cloned().collect();

        Ok(Self {
            sweep_cfg,
            boards,
            turns,
            hazard_void_pairs,
            hmoves,
            lucks,
            sk_combos,
            cmds,
            decks,
            move_steps,
            power_uses,
            fresh_hexes,
            target_range,
            feature_plan,
            per_board_total,
            total_configs,
            board_set,
            turn_set,
            hv_map,
            hm_set,
            luck_set,
            sk_by_key,
            cmd_set,
            deck_set,
            ms_set,
            pu_set,
            fh_set,
            coprime_stride,
        })
    }
}
