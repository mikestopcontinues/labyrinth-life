use super::features::build_feature_plan_spec;
use super::keys::{
    effective_chapters_mode, effective_creativity_mode, effective_deck_exhaustion,
    effective_faith_mode, effective_fresh_hex, effective_goal_swap, effective_greed_reinvention,
    effective_know_how, effective_last_lap_finale, effective_market_mode,
    effective_mid_stride_play, effective_power_use, effective_side_hustle_mode,
    effective_two_player_mode, is_zero_void_hazard,
};
use super::types::{
    BoardId, FeaturePlanDomains, FeaturePlanSpec, HazardVoidPair, SkCombo, SweepConfig,
    TargetRangeConfig,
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

fn validate_optional_axis(
    raw: &[String],
    default_val: &str,
    axis_name: &str,
    allowed: &[&str],
    normalize: fn(&str) -> &'static str,
) -> Result<Vec<String>, String> {
    if raw.is_empty() {
        return Ok(vec![default_val.to_owned()]);
    }
    for s in raw {
        if !allowed.contains(&s.as_str()) {
            return Err(format!("unknown {axis_name}: {s}"));
        }
    }
    Ok(dedup_strings(
        &raw.iter()
            .map(|s| normalize(s).to_owned())
            .collect::<Vec<_>>(),
    ))
}

#[derive(Debug, Clone)]
pub struct CartesianSpace {
    pub sweep_cfg: SweepConfig,
    pub boards: Vec<BoardId>,
    pub turns: Vec<String>,
    pub hazard_void_pairs: Vec<HazardVoidPair>,
    pub hmoves: Vec<String>,
    pub sk_combos: Vec<SkCombo>,
    pub cmds: Vec<String>,
    pub decks: Vec<String>,
    pub move_steps: Vec<String>,
    pub power_uses: Vec<String>,
    pub fresh_hexes: Vec<String>,
    pub chapters_modes: Vec<String>,
    pub side_hustle_modes: Vec<String>,
    pub greed_reinventions: Vec<String>,
    pub last_lap_finales: Vec<String>,
    pub mid_stride_plays: Vec<String>,
    pub faith_modes: Vec<String>,
    pub two_player_modes: Vec<String>,
    pub target_range: TargetRangeConfig,
    pub feature_plan: FeaturePlanSpec,
    pub per_board_total: usize,
    pub total_configs: usize,

    pub(super) board_set: HashSet<BoardId>,
    pub(super) turn_set: HashSet<String>,
    pub(super) hv_map: HashMap<(String, String, String, String, String), usize>,
    pub(super) hm_set: HashSet<String>,
    pub(super) sk_by_key: HashMap<String, usize>,
    pub(super) cmd_set: HashSet<String>,
    pub(super) deck_set: HashSet<String>,
    pub(super) ms_set: HashSet<String>,
    pub(super) pu_set: HashSet<String>,
    pub(super) fh_set: HashSet<String>,
    pub(super) ch_set: HashSet<String>,
    pub(super) sh_set: HashSet<String>,
    pub(super) gr_set: HashSet<String>,
    pub(super) ll_set: HashSet<String>,
    pub(super) mid_set: HashSet<String>,
    pub(super) fa_set: HashSet<String>,
    pub(super) tp_set: HashSet<String>,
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
        let raw_lucks = dedup_strings(&sweep_cfg.axes.luck);
        let cmds = dedup_strings(&sweep_cfg.axes.command);
        let decks: Vec<String> = dedup_strings(
            &sweep_cfg
                .axes
                .deck_exhaustion
                .iter()
                .map(|d| effective_deck_exhaustion(d).to_owned())
                .collect::<Vec<_>>(),
        );
        if turns.is_empty() || hmoves.is_empty() || cmds.is_empty() || decks.is_empty() {
            return Err("SweepConfig has an empty required axis".to_owned());
        }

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
        for l in &raw_lucks {
            if !matches!(
                l.as_str(),
                "draw2-keep3" | "draw3-keep3" | "replace-hand" | "top-deck-power" | "sanctuary"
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
            if !matches!(
                d.as_str(),
                "" | "reshuffle" | "reshuffle-sd" | "no-reshuffle-sd"
            ) {
                return Err(format!("unknown deck_exhaustion: {d}"));
            }
        }

        let move_steps = if sweep_cfg.axes.move_steps.is_empty() {
            vec!["5".to_owned()]
        } else {
            for s in &sweep_cfg.axes.move_steps {
                if !matches!(s.as_str(), "" | "5") {
                    return Err(format!("unknown move_steps: {s}"));
                }
            }
            vec!["5".to_owned()]
        };
        let power_uses = validate_optional_axis(
            &sweep_cfg.axes.power_use,
            "mandatory",
            "power_use",
            &["", "mandatory", "optional"],
            effective_power_use,
        )?;
        let fresh_hexes = validate_optional_axis(
            &sweep_cfg.axes.fresh_hex,
            "off",
            "fresh_hex",
            &["", "off", "once-per-turn", "exclude-turn-start"],
            effective_fresh_hex,
        )?;
        let goal_swap_list = if sweep_cfg.axes.goal_swap.is_empty() {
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
        let market_list = validate_optional_axis(
            &sweep_cfg.axes.market_mode,
            "blind-deck",
            "market_mode",
            &["", "blind-deck", "open2", "open-2", "open3", "open-3"],
            effective_market_mode,
        )?;
        let creativity_list = if sweep_cfg.axes.creativity_mode.is_empty() {
            vec!["board-only".to_owned()]
        } else {
            for s in &sweep_cfg.axes.creativity_mode {
                if !matches!(s.as_str(), "" | "board-only" | "board-or-market") {
                    return Err(format!("unknown creativity_mode: {s}"));
                }
            }
            dedup_strings(
                &sweep_cfg
                    .axes
                    .creativity_mode
                    .iter()
                    .map(|s| {
                        if s == "board-or-market" {
                            "board-or-market".to_owned()
                        } else {
                            "board-only".to_owned()
                        }
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let chapters_modes = validate_optional_axis(
            &sweep_cfg.axes.chapters_mode,
            "off",
            "chapters_mode",
            &["", "off", "midlife-50", "late-twist-66", "three-act-33-66"],
            effective_chapters_mode,
        )?;
        let side_hustle_modes = validate_optional_axis(
            &sweep_cfg.axes.side_hustle_mode,
            "off",
            "side_hustle_mode",
            &["", "off", "luck-only", "know-how-only", "greed-only"],
            effective_side_hustle_mode,
        )?;
        let greed_reinventions = validate_optional_axis(
            &sweep_cfg.axes.greed_reinvention,
            "off",
            "greed_reinvention",
            &["", "off", "on"],
            effective_greed_reinvention,
        )?;
        let last_lap_finales = validate_optional_axis(
            &sweep_cfg.axes.last_lap_finale,
            "off",
            "last_lap_finale",
            &["", "off", "on", "earliest-tie"],
            effective_last_lap_finale,
        )?;
        let mid_stride_plays = validate_optional_axis(
            &sweep_cfg.axes.mid_stride_play,
            "off",
            "mid_stride_play",
            &["", "off", "on"],
            effective_mid_stride_play,
        )?;
        let faith_modes = validate_optional_axis(
            &sweep_cfg.axes.faith_mode,
            "own-goal-only",
            "faith_mode",
            &["", "own-goal-only", "table-goal-fallback"],
            effective_faith_mode,
        )?;
        let two_player_modes = validate_optional_axis(
            &sweep_cfg.axes.two_player_mode,
            "standard",
            "two_player_mode",
            &["", "standard", "twin-explorers-min", "twin-explorers-sum"],
            effective_two_player_mode,
        )?;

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

        // Coherent (hazards, void_rule, goal_swap, market_mode, creativity_mode) factor:
        // - `optional-swap` + zero-void filtered when `require_coherent`
        // - `OpenMarket` (`open-2`/`open-3`) structurally excludes `goal_swap == "crossroads3"`
        // - `creativity_mode == "board-or-market"` strictly requires `OpenMarket`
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
                for gs in &gs_choices {
                    for mkt in &market_list {
                        if mkt != "blind-deck" && gs == "crossroads3" {
                            continue;
                        }
                        let cr_choices: Vec<String> = if mkt == "blind-deck" {
                            vec!["board-only".to_owned()]
                        } else {
                            creativity_list.clone()
                        };
                        for cr in cr_choices {
                            let eff_cr = effective_creativity_mode(mkt, &cr).to_owned();
                            let key = (
                                hazards.clone(),
                                void_rule.clone(),
                                gs.clone(),
                                mkt.clone(),
                                eff_cr.clone(),
                            );
                            if hv_map.contains_key(&key) {
                                continue;
                            }
                            hv_map.insert(key, hazard_void_pairs.len());
                            hazard_void_pairs.push(HazardVoidPair {
                                hazards: hazards.clone(),
                                void_rule: void_rule.clone(),
                                goal_swap: gs.clone(),
                                market_mode: mkt.clone(),
                                creativity_mode: eff_cr,
                                coherent,
                            });
                        }
                    }
                }
            }
        }
        if hazard_void_pairs.is_empty() {
            return Err("SweepConfig produced 0 valid hazard/void/market combinations".to_owned());
        }

        // Coherent (luck, sanctuary_slot, sanctuary_mode, know_how_override) factor:
        // - `sanctuary_slot == "luck"` pairs exclusively with `luck == "sanctuary"`
        // - non-`luck` sanctuary slots pair exclusively with non-`sanctuary` luck modes
        let non_sanc_lucks: Vec<String> = raw_lucks
            .iter()
            .filter(|l| l.as_str() != "sanctuary")
            .cloned()
            .collect();
        let raw_sm_list = if sweep_cfg.axes.sanctuary_mode.is_empty() {
            vec!["perim-only".to_owned()]
        } else {
            dedup_strings(&sweep_cfg.axes.sanctuary_mode)
        };
        let has_none_slot = sweep_cfg.axes.sanctuary_slot.iter().any(|s| s == "none");
        let has_active_slot = sweep_cfg.axes.sanctuary_slot.iter().any(|s| s != "none");
        let mut sm_list = Vec::with_capacity(raw_sm_list.len());
        for sm in &raw_sm_list {
            if sm == "none" && has_none_slot {
                continue;
            }
            if !matches!(
                sm.as_str(),
                "perim-only" | "perim-inhab" | "self-and-perim" | "self-only" | "self-or-perim"
            ) {
                return Err(format!("unknown sanctuary_mode: {sm}"));
            }
            sm_list.push(sm.clone());
        }
        if has_active_slot && sm_list.is_empty() {
            return Err("active sanctuary_slot requires a non-none sanctuary_mode".to_owned());
        }
        let kh_list = if sweep_cfg.axes.know_how_override.is_empty() {
            vec!["remove-only".to_owned()]
        } else {
            dedup_strings(&sweep_cfg.axes.know_how_override)
        };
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
        let lk_slug = |l: &str| match l {
            "draw3-keep3" => "d3",
            "draw2-keep3" => "d2",
            "top-deck-power" => "td",
            "sanctuary" => "sc",
            _ => "rh",
        };

        let mut sk_combos = Vec::new();
        let mut sk_by_key = HashMap::new();
        let mut push_sk = |luck: &str, slot: &str, mode: &str, kh_ov: &str, slug: String| {
            let sk_key = format!("{slot}|{mode}|{kh_ov}");
            let combo_key = format!("{luck}|{sk_key}");
            if sk_by_key.contains_key(&combo_key) {
                return;
            }
            sk_by_key.insert(combo_key.clone(), sk_combos.len());
            sk_combos.push(SkCombo {
                luck: luck.to_owned(),
                slot: slot.to_owned(),
                mode: mode.to_owned(),
                kh_ov: kh_ov.to_owned(),
                slug,
                sk_key,
                combo_key,
            });
        };
        for slot in dedup_strings(&sweep_cfg.axes.sanctuary_slot) {
            match slot.as_str() {
                "luck" => {
                    for sm in &sm_list {
                        for kh in &kh_list {
                            let eff_kh = effective_know_how("luck", kh);
                            push_sk(
                                "sanctuary",
                                "luck",
                                sm,
                                eff_kh,
                                format!("lk-{}-{}", sm_slug(sm), kh_slug(eff_kh)),
                            );
                        }
                    }
                }
                "none" => {
                    for lk in &non_sanc_lucks {
                        for kh in &kh_list {
                            let eff_kh = effective_know_how("none", kh);
                            push_sk(
                                lk,
                                "none",
                                "none",
                                eff_kh,
                                format!("{}-none-{}", lk_slug(lk), kh_slug(eff_kh)),
                            );
                        }
                    }
                }
                "know-how" => {
                    for lk in &non_sanc_lucks {
                        for sm in &sm_list {
                            push_sk(
                                lk,
                                "know-how",
                                sm,
                                "",
                                format!("{}-kh-{}", lk_slug(lk), sm_slug(sm)),
                            );
                        }
                    }
                }
                "deviance" => {
                    for lk in &non_sanc_lucks {
                        for sm in &sm_list {
                            for kh in &kh_list {
                                let eff_kh = effective_know_how("deviance", kh);
                                push_sk(
                                    lk,
                                    "deviance",
                                    sm,
                                    eff_kh,
                                    format!(
                                        "{}-dev-{}-{}",
                                        lk_slug(lk),
                                        sm_slug(sm),
                                        kh_slug(eff_kh)
                                    ),
                                );
                            }
                        }
                    }
                }
                _ => return Err(format!("unknown sanctuary_slot: {slot}")),
            }
        }
        if sk_combos.is_empty() {
            return Err("SweepConfig produced 0 valid luck/sanctuary combinations".to_owned());
        }

        let tail = |xs: &[String]| -> Vec<String> { xs.iter().skip(1).cloned().collect() };
        let collect_hv = |f: fn(&HazardVoidPair) -> &str| {
            dedup_strings(
                &hazard_void_pairs
                    .iter()
                    .map(|p| f(p).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        let collect_sk = |f: fn(&SkCombo) -> &str| {
            dedup_strings(&sk_combos.iter().map(|s| f(s).to_owned()).collect::<Vec<_>>())
        };
        let active_hazards = collect_hv(|p| &p.hazards);
        let active_voids = collect_hv(|p| &p.void_rule);
        let active_goal_swaps = collect_hv(|p| &p.goal_swap);
        let active_markets = collect_hv(|p| &p.market_mode);
        let active_creativities = collect_hv(|p| &p.creativity_mode);
        let active_lucks = collect_sk(|s| &s.luck);
        let active_sks = collect_sk(|s| &s.sk_key);
        let active_slots = collect_sk(|s| &s.slot);

        let boards_s: Vec<String> = boards
            .iter()
            .skip(1)
            .map(|b| b.as_str().to_owned())
            .collect();
        let feature_plan = build_feature_plan_spec(
            &FeaturePlanDomains {
                boards: &boards_s,
                turns: &tail(&turns),
                hazards: &tail(&active_hazards),
                voids: &tail(&active_voids),
                hmoves: &tail(&hmoves),
                lucks: &tail(&active_lucks),
                sks: &tail(&active_sks),
                cmds: &tail(&cmds),
                decks: &tail(&decks),
                move_steps: &tail(&move_steps),
                power_uses: &tail(&power_uses),
                fresh_hexes: &tail(&fresh_hexes),
                goal_swaps: &tail(&active_goal_swaps),
                slots: &tail(&active_slots),
                market_modes: &tail(&active_markets),
                chapters_modes: &tail(&chapters_modes),
                side_hustle_modes: &tail(&side_hustle_modes),
                greed_reinventions: &tail(&greed_reinventions),
                last_lap_finales: &tail(&last_lap_finales),
                mid_stride_plays: &tail(&mid_stride_plays),
                creativity_modes: &tail(&active_creativities),
                faith_modes: &tail(&faith_modes),
                two_player_modes: &tail(&two_player_modes),
            },
            target_range,
        );

        let factors = [
            turns.len(),
            hazard_void_pairs.len(),
            hmoves.len(),
            sk_combos.len(),
            cmds.len(),
            decks.len(),
            move_steps.len(),
            power_uses.len(),
            fresh_hexes.len(),
            chapters_modes.len(),
            side_hustle_modes.len(),
            greed_reinventions.len(),
            last_lap_finales.len(),
            mid_stride_plays.len(),
            faith_modes.len(),
            two_player_modes.len(),
        ];
        let mut per_board_total = 1usize;
        for f in factors {
            per_board_total = per_board_total
                .checked_mul(f)
                .ok_or_else(|| "CartesianSpace per_board_total overflowed usize".to_owned())?;
        }
        let total_configs = per_board_total
            .checked_mul(boards.len())
            .ok_or_else(|| "CartesianSpace total_configs overflowed usize".to_owned())?;
        let coprime_stride = pick_coprime_stride(per_board_total);

        Ok(Self {
            sweep_cfg,
            board_set,
            turn_set: turns.iter().cloned().collect(),
            hv_map,
            hm_set: hmoves.iter().cloned().collect(),
            sk_by_key,
            cmd_set: cmds.iter().cloned().collect(),
            deck_set: decks.iter().cloned().collect(),
            ms_set: move_steps.iter().cloned().collect(),
            pu_set: power_uses.iter().cloned().collect(),
            fh_set: fresh_hexes.iter().cloned().collect(),
            ch_set: chapters_modes.iter().cloned().collect(),
            sh_set: side_hustle_modes.iter().cloned().collect(),
            gr_set: greed_reinventions.iter().cloned().collect(),
            ll_set: last_lap_finales.iter().cloned().collect(),
            mid_set: mid_stride_plays.iter().cloned().collect(),
            fa_set: faith_modes.iter().cloned().collect(),
            tp_set: two_player_modes.iter().cloned().collect(),
            boards,
            turns,
            hazard_void_pairs,
            hmoves,
            sk_combos,
            cmds,
            decks,
            move_steps,
            power_uses,
            fresh_hexes,
            chapters_modes,
            side_hustle_modes,
            greed_reinventions,
            last_lap_finales,
            mid_stride_plays,
            faith_modes,
            two_player_modes,
            target_range,
            feature_plan,
            per_board_total,
            total_configs,
            coprime_stride,
        })
    }
}
