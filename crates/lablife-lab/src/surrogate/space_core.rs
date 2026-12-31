use super::factor_space::{FactorAxisSpec, FactorSpace};
use super::features::build_feature_plan_spec;
pub(super) use super::space_validate::dedup_strings;
use super::space_validate::{
    pick_coprime_stride, validate_optional_axis, validate_sampler_config,
    validate_sweep_axis_values,
};
use super::types::{
    BoardId, FeaturePlanDomains, FeaturePlanSpec, SkCombo, SweepConfig, TargetRangeConfig,
};
use lablife_core::AxisId;
use std::collections::HashSet;

pub(super) const AXIS_GREED: usize = 0;
pub(super) const AXIS_SIDE_HUSTLE: usize = 1;
pub(super) const AXIS_CHAPTERS: usize = 2;
pub(super) const AXIS_CHARM: usize = 3;
pub(super) const AXIS_STEALTH: usize = 4;
pub(super) const AXIS_CMD: usize = 5;
pub(super) const AXIS_SK: usize = 6;
pub(super) const AXIS_GOAL_SWAP: usize = 7;
pub(super) const AXIS_FRESH_HEX: usize = 8;
pub(super) const AXIS_HMOVE: usize = 9;
pub(super) const AXIS_BOARD: usize = 10;
pub(super) const MP_AXIS_COUNT: usize = 11;

/// Source-compatible alias emphasizing that [`CartesianSpace`] is the Labyrinth Life MP adapter
/// sitting over the game-agnostic [`FactorSpace`] core.
pub type MpAxisSpaceAdapter = CartesianSpace;

#[derive(Debug, Clone)]
pub struct CartesianSpace {
    pub sweep_cfg: SweepConfig,
    pub boards: Vec<BoardId>,
    pub hmoves: Vec<String>,
    pub fresh_hexes: Vec<String>,
    pub goal_swaps: Vec<String>,
    pub sk_combos: Vec<SkCombo>,
    pub cmds: Vec<String>,
    pub stealth_modes: Vec<String>,
    pub charm_modes: Vec<String>,
    pub chapters_modes: Vec<String>,
    pub side_hustle_modes: Vec<String>,
    pub greed_reinventions: Vec<String>,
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

        let hmoves = validate_sweep_axis_values(&sweep_cfg.axes.hazard_move, AxisId::HazardMove)?;
        let fresh_hexes = validate_optional_axis(&sweep_cfg.axes.fresh_hex, AxisId::FreshHex)?;
        let goal_swaps = validate_optional_axis(&sweep_cfg.axes.goal_swap, AxisId::GoalSwap)?;
        let raw_lucks = validate_sweep_axis_values(&sweep_cfg.axes.luck, AxisId::Luck)?;
        let raw_phils =
            validate_optional_axis(&sweep_cfg.axes.philosophy_mode, AxisId::Philosophy)?;
        let cmds = validate_sweep_axis_values(&sweep_cfg.axes.command, AxisId::Command)?;
        let stealth_modes = validate_optional_axis(&sweep_cfg.axes.stealth_mode, AxisId::Stealth)?;
        let charm_modes = validate_optional_axis(&sweep_cfg.axes.charm_mode, AxisId::Charm)?;
        let chapters_modes =
            validate_optional_axis(&sweep_cfg.axes.chapters_mode, AxisId::Chapters)?;
        let side_hustle_modes =
            validate_optional_axis(&sweep_cfg.axes.side_hustle_mode, AxisId::SideHustle)?;
        let greed_reinventions =
            validate_optional_axis(&sweep_cfg.axes.greed_reinvention, AxisId::GreedReinvention)?;

        if hmoves.is_empty() || cmds.is_empty() {
            return Err("SweepConfig has an empty required axis".to_owned());
        }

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

        // Coherent algebraic DefenseSlot factor:
        // - `none`: non-sanctuary luck x non-sanctuary philosophy (max 3 * 4 = 12)
        // - `know-how`: scope x non-sanctuary luck x non-sanctuary philosophy (max 5 * 3 * 4 = 60)
        // - `luck`: scope x `luck=sanctuary` x non-sanctuary philosophy (max 5 * 4 = 20)
        // - `philosophy`: scope x non-sanctuary luck x `philosophy=sanctuary` (max 5 * 3 = 15)
        // Full coherent DefenseSlot count = 107.
        let slots_list =
            validate_sweep_axis_values(&sweep_cfg.axes.sanctuary_slot, AxisId::SanctuarySlot)?;
        if slots_list.is_empty() {
            return Err("SweepConfig must include at least 1 sanctuary_slot".to_owned());
        }
        let non_sanc_lucks: Vec<String> = raw_lucks
            .iter()
            .filter(|l| l.as_str() != "sanctuary")
            .cloned()
            .collect();
        let non_sanc_phils: Vec<String> = raw_phils
            .iter()
            .filter(|p| p.as_str() != "sanctuary")
            .cloned()
            .collect();
        let has_none_slot = slots_list.iter().any(|s| s == "none");
        let has_active_slot = slots_list.iter().any(|s| s != "none");
        let raw_sm_list = if sweep_cfg.axes.sanctuary_mode.is_empty() {
            vec![AxisId::SanctuaryMode.rules_default().to_owned()]
        } else {
            dedup_strings(&sweep_cfg.axes.sanctuary_mode)
        };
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

        let sm_slug = |m: &str| match m {
            "self-or-perim" => "sr",
            "self-and-perim" => "sp",
            "card-only" => "co",
            "self-or-card" => "sc",
            "self-and-card" => "ac",
            _ => "nn",
        };
        let lk_slug = |l: &str| match l {
            "draw3-keep3" => "d3",
            "draw2-keep3" => "d2",
            "replace-hand" => "rh",
            _ => "ls",
        };
        let ph_slug = |p: &str| match p {
            "discard-blind-top" => "pb",
            "discard-draw2-pick1" => "p2",
            "discard-draw1-hand" => "p1",
            "keep-goal-hand" => "pk",
            _ => "ps",
        };

        let mut sk_combos = Vec::new();
        let mut sk_seen = HashSet::new();
        let mut push_sk = |luck: &str, phil: &str, slot: &str, mode: &str, slug: String| {
            let sk_key = format!("{slot}|{mode}");
            let combo_key = format!("{luck}|{phil}|{sk_key}");
            if !sk_seen.insert(combo_key.clone()) {
                return;
            }
            sk_combos.push(SkCombo {
                luck: luck.to_owned(),
                philosophy: phil.to_owned(),
                slot: slot.to_owned(),
                mode: mode.to_owned(),
                slug,
                sk_key,
                combo_key,
            });
        };

        for slot in slots_list {
            match slot.as_str() {
                "none" => {
                    for lk in &non_sanc_lucks {
                        for ph in &non_sanc_phils {
                            push_sk(
                                lk,
                                ph,
                                "none",
                                "none",
                                format!("{}-{}-none", lk_slug(lk), ph_slug(ph)),
                            );
                        }
                    }
                }
                "know-how" => {
                    for lk in &non_sanc_lucks {
                        for ph in &non_sanc_phils {
                            for sm in &sm_list {
                                push_sk(
                                    lk,
                                    ph,
                                    "know-how",
                                    sm,
                                    format!("{}-{}-kh-{}", lk_slug(lk), ph_slug(ph), sm_slug(sm)),
                                );
                            }
                        }
                    }
                }
                "luck" => {
                    for ph in &non_sanc_phils {
                        for sm in &sm_list {
                            push_sk(
                                "sanctuary",
                                ph,
                                "luck",
                                sm,
                                format!("lk-{}-{}", ph_slug(ph), sm_slug(sm)),
                            );
                        }
                    }
                }
                "philosophy" => {
                    for lk in &non_sanc_lucks {
                        for sm in &sm_list {
                            push_sk(
                                lk,
                                "sanctuary",
                                "philosophy",
                                sm,
                                format!("ph-{}-{}", lk_slug(lk), sm_slug(sm)),
                            );
                        }
                    }
                }
                _ => return Err(format!("unknown sanctuary_slot: {slot}")),
            }
        }
        if sk_combos.is_empty() {
            return Err("SweepConfig produced 0 valid DefenseSlot combinations".to_owned());
        }

        let tail = |xs: &[String]| -> Vec<String> { xs.iter().skip(1).cloned().collect() };
        let collect_sk = |f: fn(&SkCombo) -> &str| {
            dedup_strings(
                &sk_combos
                    .iter()
                    .map(|s| f(s).to_owned())
                    .collect::<Vec<_>>(),
            )
        };
        let active_lucks = collect_sk(|s| &s.luck);
        let active_phils = collect_sk(|s| &s.philosophy);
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
                hmoves: &tail(&hmoves),
                fresh_hexes: &tail(&fresh_hexes),
                goal_swaps: &tail(&goal_swaps),
                lucks: &tail(&active_lucks),
                philosophies: &tail(&active_phils),
                sks: &tail(&active_sks),
                slots: &tail(&active_slots),
                cmds: &tail(&cmds),
                stealth_modes: &tail(&stealth_modes),
                charm_modes: &tail(&charm_modes),
                chapters_modes: &tail(&chapters_modes),
                side_hustle_modes: &tail(&side_hustle_modes),
                greed_reinventions: &tail(&greed_reinventions),
            },
            target_range,
        );

        let board_levels: Vec<String> = boards.iter().map(|b| b.as_str().to_owned()).collect();
        let sk_levels: Vec<String> = sk_combos.iter().map(|s| s.combo_key.clone()).collect();
        let factor_space = FactorSpace::try_new(vec![
            FactorAxisSpec::new("greed_reinvention", greed_reinventions.iter().cloned()),
            FactorAxisSpec::new("side_hustle_mode", side_hustle_modes.iter().cloned()),
            FactorAxisSpec::new("chapters_mode", chapters_modes.iter().cloned()),
            FactorAxisSpec::new("charm_mode", charm_modes.iter().cloned()),
            FactorAxisSpec::new("stealth_mode", stealth_modes.iter().cloned()),
            FactorAxisSpec::new("command", cmds.iter().cloned()),
            FactorAxisSpec::new("defense_slot_combo", sk_levels),
            FactorAxisSpec::new("goal_swap", goal_swaps.iter().cloned()),
            FactorAxisSpec::new("fresh_hex", fresh_hexes.iter().cloned()),
            FactorAxisSpec::new("hazard_move", hmoves.iter().cloned()),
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
            hmoves,
            fresh_hexes,
            goal_swaps,
            sk_combos,
            cmds,
            stealth_modes,
            charm_modes,
            chapters_modes,
            side_hustle_modes,
            greed_reinventions,
            target_range,
            feature_plan,
            per_board_total,
            total_configs,
            factor_space,
            coprime_stride,
        })
    }
}
