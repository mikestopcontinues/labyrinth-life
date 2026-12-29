use super::factor_space::{FactorAxisSpec, FactorSpace};
use super::features::build_feature_plan_spec;
use super::keys::{effective_creativity_mode, effective_know_how, is_zero_void_hazard};
pub(super) use super::space_validate::dedup_strings;
use super::space_validate::{
    pick_coprime_stride, validate_optional_axis, validate_sampler_config,
    validate_sweep_axis_values,
};
use super::types::{
    BoardId, FeaturePlanDomains, FeaturePlanSpec, HazardVoidPair, SkCombo, SweepConfig,
    TargetRangeConfig,
};
use lablife_core::AxisId;
use std::collections::HashSet;

pub(super) const AXIS_TWO_PLAYER: usize = 0;
pub(super) const AXIS_FAITH: usize = 1;
pub(super) const AXIS_MID_STRIDE: usize = 2;
pub(super) const AXIS_LAST_LAP: usize = 3;
pub(super) const AXIS_GREED: usize = 4;
pub(super) const AXIS_SIDE_HUSTLE: usize = 5;
pub(super) const AXIS_CHAPTERS: usize = 6;
pub(super) const AXIS_FRESH_HEX: usize = 7;
pub(super) const AXIS_POWER_USE: usize = 8;
pub(super) const AXIS_MOVE_STEPS: usize = 9;
pub(super) const AXIS_DECK: usize = 10;
pub(super) const AXIS_CMD: usize = 11;
pub(super) const AXIS_SK: usize = 12;
pub(super) const AXIS_HMOVE: usize = 13;
pub(super) const AXIS_HV: usize = 14;
pub(super) const AXIS_TURN: usize = 15;
pub(super) const AXIS_BOARD: usize = 16;
pub(super) const MP_AXIS_COUNT: usize = 17;

pub(super) fn format_hv_level(
    hazards: &str,
    void_rule: &str,
    goal_swap: &str,
    market_mode: &str,
    creativity_mode: &str,
) -> String {
    format!("{hazards}|{void_rule}|{goal_swap}|{market_mode}|{creativity_mode}")
}

/// Source-compatible alias emphasizing that [`CartesianSpace`] is the Labyrinth Life MP adapter
/// sitting over the game-agnostic [`FactorSpace`] core.
pub type MpAxisSpaceAdapter = CartesianSpace;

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

    pub(super) factor_space: FactorSpace,
    pub(super) coprime_stride: usize,
}

impl CartesianSpace {
    /// Returns the underlying game-agnostic declarative [`FactorSpace`] backing this MP adapter.
    #[must_use]
    pub const fn factor_space(&self) -> &FactorSpace {
        &self.factor_space
    }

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

        let turns = validate_sweep_axis_values(&sweep_cfg.axes.turn_order, AxisId::TurnOrder)?;
        let hmoves = validate_sweep_axis_values(&sweep_cfg.axes.hazard_move, AxisId::HazardMove)?;
        let raw_lucks = validate_sweep_axis_values(&sweep_cfg.axes.luck, AxisId::Luck)?;
        let cmds = validate_sweep_axis_values(&sweep_cfg.axes.command, AxisId::Command)?;
        let decks =
            validate_sweep_axis_values(&sweep_cfg.axes.deck_exhaustion, AxisId::DeckExhaustion)?;
        if turns.is_empty() || hmoves.is_empty() || cmds.is_empty() || decks.is_empty() {
            return Err("SweepConfig has an empty required axis".to_owned());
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
        let power_uses = validate_optional_axis(&sweep_cfg.axes.power_use, AxisId::PowerUse)?;
        let fresh_hexes = validate_optional_axis(&sweep_cfg.axes.fresh_hex, AxisId::FreshHex)?;
        let goal_swap_list = validate_optional_axis(&sweep_cfg.axes.goal_swap, AxisId::GoalSwap)?;
        let market_list = validate_optional_axis(&sweep_cfg.axes.market_mode, AxisId::Market)?;
        let creativity_list =
            validate_optional_axis(&sweep_cfg.axes.creativity_mode, AxisId::Creativity)?;
        let chapters_modes =
            validate_optional_axis(&sweep_cfg.axes.chapters_mode, AxisId::Chapters)?;
        let side_hustle_modes =
            validate_optional_axis(&sweep_cfg.axes.side_hustle_mode, AxisId::SideHustle)?;
        let greed_reinventions =
            validate_optional_axis(&sweep_cfg.axes.greed_reinvention, AxisId::GreedReinvention)?;
        let last_lap_finales =
            validate_optional_axis(&sweep_cfg.axes.last_lap_finale, AxisId::LastLap)?;
        let mid_stride_plays =
            validate_optional_axis(&sweep_cfg.axes.mid_stride_play, AxisId::MidStride)?;
        let faith_modes = validate_optional_axis(&sweep_cfg.axes.faith_mode, AxisId::Faith)?;
        let two_player_modes =
            validate_optional_axis(&sweep_cfg.axes.two_player_mode, AxisId::TwoPlayerMode)?;

        validate_sampler_config(&sweep_cfg.sampler)?;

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
        let hazards_list = validate_sweep_axis_values(&sweep_cfg.axes.hazards, AxisId::Hazards)?;
        let void_rules_list =
            validate_sweep_axis_values(&sweep_cfg.axes.void_rule, AxisId::VoidRule)?;
        let mut hazard_void_pairs = Vec::new();
        let mut hv_seen = HashSet::new();
        let mut hv_levels = Vec::new();
        for hazards in hazards_list {
            for void_rule in &void_rules_list {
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
                            let level = format_hv_level(&hazards, void_rule, gs, mkt, &eff_cr);
                            if !hv_seen.insert(level.clone()) {
                                continue;
                            }
                            hv_levels.push(level);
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
        let slots_list =
            validate_sweep_axis_values(&sweep_cfg.axes.sanctuary_slot, AxisId::SanctuarySlot)?;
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
        let has_none_slot = slots_list.iter().any(|s| s == "none");
        let has_active_slot = slots_list.iter().any(|s| s != "none");
        let mut sm_raw_norm = Vec::with_capacity(raw_sm_list.len());
        for sm in &raw_sm_list {
            if sm == "none" && has_none_slot {
                continue;
            }
            let norm = AxisId::SanctuaryMode
                .normalize_sweep_option(sm)
                .ok_or_else(|| format!("unknown sanctuary_mode: {sm}"))?;
            sm_raw_norm.push(norm.to_owned());
        }
        let sm_list = dedup_strings(&sm_raw_norm);
        if has_active_slot && sm_list.is_empty() {
            return Err("active sanctuary_slot requires a non-none sanctuary_mode".to_owned());
        }
        let kh_list = if sweep_cfg.axes.know_how_override.is_empty() {
            vec!["remove-only".to_owned()]
        } else {
            let mut out = Vec::with_capacity(sweep_cfg.axes.know_how_override.len());
            for kh in &sweep_cfg.axes.know_how_override {
                if kh.is_empty() {
                    out.push(String::new());
                } else {
                    let norm = AxisId::KnowHowOverride
                        .normalize_sweep_option(kh)
                        .ok_or_else(|| format!("unknown know_how_override: {kh}"))?;
                    out.push(norm.to_owned());
                }
            }
            dedup_strings(&out)
        };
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
        let mut sk_seen = HashSet::new();
        let mut push_sk = |luck: &str, slot: &str, mode: &str, kh_ov: &str, slug: String| {
            let sk_key = format!("{slot}|{mode}|{kh_ov}");
            let combo_key = format!("{luck}|{sk_key}");
            if !sk_seen.insert(combo_key.clone()) {
                return;
            }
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
        for slot in slots_list {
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
            dedup_strings(
                &sk_combos
                    .iter()
                    .map(|s| f(s).to_owned())
                    .collect::<Vec<_>>(),
            )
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

        let board_levels: Vec<String> = boards.iter().map(|b| b.as_str().to_owned()).collect();
        let sk_levels: Vec<String> = sk_combos.iter().map(|s| s.combo_key.clone()).collect();
        let factor_space = FactorSpace::try_new(vec![
            FactorAxisSpec::new("two_player_mode", two_player_modes.iter().cloned()),
            FactorAxisSpec::new("faith_mode", faith_modes.iter().cloned()),
            FactorAxisSpec::new("mid_stride_play", mid_stride_plays.iter().cloned()),
            FactorAxisSpec::new("last_lap_finale", last_lap_finales.iter().cloned()),
            FactorAxisSpec::new("greed_reinvention", greed_reinventions.iter().cloned()),
            FactorAxisSpec::new("side_hustle_mode", side_hustle_modes.iter().cloned()),
            FactorAxisSpec::new("chapters_mode", chapters_modes.iter().cloned()),
            FactorAxisSpec::new("fresh_hex", fresh_hexes.iter().cloned()),
            FactorAxisSpec::new("power_use", power_uses.iter().cloned()),
            FactorAxisSpec::new("move_steps", move_steps.iter().cloned()),
            FactorAxisSpec::new("deck_exhaustion", decks.iter().cloned()),
            FactorAxisSpec::new("command", cmds.iter().cloned()),
            FactorAxisSpec::new("luck_sanctuary_combo", sk_levels),
            FactorAxisSpec::new("hazard_move", hmoves.iter().cloned()),
            FactorAxisSpec::new("hazard_void_market_combo", hv_levels),
            FactorAxisSpec::new("turn_order", turns.iter().cloned()),
            FactorAxisSpec::new("board", board_levels),
        ])
        .map_err(|e| e.to_string())?;
        let per_board_total = factor_space
            .axis_stride(AXIS_BOARD)
            .ok_or_else(|| "CartesianSpace missing board axis stride".to_owned())?;
        let total_configs = factor_space.total_size();
        let coprime_stride = pick_coprime_stride(per_board_total);

        Ok(Self {
            sweep_cfg,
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
            factor_space,
            coprime_stride,
        })
    }
}
