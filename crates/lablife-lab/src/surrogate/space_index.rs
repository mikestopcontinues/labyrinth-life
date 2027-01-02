use super::features::{build_feature_plan_spec, eval_feature_sparse_avg};
use super::keys::{
    NormalizedAxes, effective_chapters_mode, effective_charm_mode, effective_fresh_hex,
    effective_goal_swap, effective_greed_reinvention, effective_side_hustle_mode,
    effective_stealth_mode, format_decoupled_label, full_key, parse_config_key_axes,
};
use super::space_core::{
    AXIS_BOARD, AXIS_CHAPTERS, AXIS_CHARM, AXIS_CMD, AXIS_FRESH_HEX, AXIS_GOAL_SWAP, AXIS_GREED,
    AXIS_HMOVE, AXIS_SIDE_HUSTLE, AXIS_SK, AXIS_STEALTH, CartesianSpace, MP_AXIS_COUNT,
    dedup_strings,
};
use super::types::{
    BoardId, FeaturePlanDomains, FeaturePlanSpec, GridConfig, SkCombo, SweepConfig,
};
use crate::row::LabRow;
use lablife_audience::{RulesetAxes, try_build_ruleset_from_axes};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, Copy)]
pub struct GridConfigChoices<'a> {
    pub board: BoardId,
    pub hazard_move: &'a str,
    pub fresh_hex: &'a str,
    pub goal_swap: &'a str,
    pub sk: &'a SkCombo,
    pub command: &'a str,
    pub stealth_mode: &'a str,
    pub charm_mode: &'a str,
    pub chapters_mode: &'a str,
    pub side_hustle_mode: &'a str,
    pub greed_reinvention: &'a str,
}

impl<'a> GridConfigChoices<'a> {
    fn normalized(&self) -> NormalizedAxes<'a> {
        NormalizedAxes {
            board: self.board.as_str(),
            hazard_move: self.hazard_move,
            fresh_hex: effective_fresh_hex(self.fresh_hex),
            goal_swap: effective_goal_swap(self.goal_swap),
            sanctuary_slot: self.sk.slot.as_str(),
            sanctuary_mode: self.sk.mode.as_str(),
            luck: self.sk.luck.as_str(),
            philosophy_mode: self.sk.philosophy.as_str(),
            command: self.command,
            stealth_mode: effective_stealth_mode(self.stealth_mode),
            charm_mode: effective_charm_mode(self.charm_mode),
            chapters_mode: effective_chapters_mode(self.chapters_mode),
            side_hustle_mode: effective_side_hustle_mode(self.side_hustle_mode),
            greed_reinvention: effective_greed_reinvention(self.greed_reinvention),
        }
    }
}

fn push_extra(val: &str, reference: &str, base: &[String], extra: &mut BTreeSet<String>) {
    if val != reference && !base.iter().any(|s| s == val) {
        extra.insert(val.to_owned());
    }
}

fn extend_domain(active: &[String], extra: BTreeSet<String>) -> Vec<String> {
    let mut out = active.to_vec();
    out.extend(extra);
    out
}

/// Formats the canonical DefenseSlot/Luck/Philosophy slug component used inside config IDs.
#[must_use]
pub(super) fn format_sk_slug_parts(
    slot: &str,
    sanctuary_mode: &str,
    luck: &str,
    philosophy_mode: &str,
) -> String {
    let sm_slug = match sanctuary_mode {
        "self-or-perim" => "sr",
        "self-and-perim" => "sp",
        "card-only" => "co",
        "self-or-card" => "sc",
        "self-and-card" => "ac",
        _ => "nn",
    };
    let lk_slug = match luck {
        "draw3-keep3" => "d3",
        "draw2-keep3" => "d2",
        "replace-hand" => "rh",
        _ => "ls",
    };
    let ph_slug = match philosophy_mode {
        "discard-blind-top" => "pb",
        "discard-draw2-pick1" => "p2",
        "discard-draw1-hand" => "p1",
        "keep-goal-hand" => "pk",
        _ => "ps",
    };
    match slot {
        "none" => format!("{lk_slug}-{ph_slug}-none"),
        "know-how" => format!("{lk_slug}-{ph_slug}-kh-{sm_slug}"),
        "luck" => format!("lk-{ph_slug}-{sm_slug}"),
        "philosophy" => format!("ph-{lk_slug}-{sm_slug}"),
        other => format!("{lk_slug}-{ph_slug}-{other}"),
    }
}

/// Formats the canonical DefenseSlot/Luck/Philosophy slug component for `n`.
#[must_use]
pub fn format_sk_slug(n: &NormalizedAxes<'_>) -> String {
    format_sk_slug_parts(
        n.sanctuary_slot,
        n.sanctuary_mode,
        n.luck,
        n.philosophy_mode,
    )
}

/// Formats the canonical extra-axis suffix slug for `n`.
#[must_use]
pub fn format_extra_slug(n: &NormalizedAxes<'_>) -> String {
    let mut s = String::new();
    if n.fresh_hex == "once-per-turn" {
        s.push_str("-fh1");
    }
    match n.goal_swap {
        "draw2-pick1" => s.push_str("-gd2"),
        "draw1-pick-hand" => s.push_str("-gd1"),
        "keep-goal-hand" => s.push_str("-gkh"),
        _ => {}
    }
    match n.stealth_mode {
        "white-or-same-card" => s.push_str("-sws"),
        "same-card-only" => s.push_str("-ssc"),
        "local-teleport" => s.push_str("-slt"),
        _ => {}
    }
    match n.charm_mode {
        "peek-and-swap" => s.push_str("-cps"),
        "flip-and-peek" => s.push_str("-cfp"),
        _ => {}
    }
    match n.chapters_mode {
        "midlife-50" => s.push_str("-c50"),
        "late-twist-66" => s.push_str("-c66"),
        "three-act-33-66" => s.push_str("-c33"),
        _ => {}
    }
    match n.side_hustle_mode {
        "luck-only" => s.push_str("-shl"),
        "know-how-only" => s.push_str("-shk"),
        "greed-only" => s.push_str("-shg"),
        _ => {}
    }
    if n.greed_reinvention == "on" {
        s.push_str("-gr");
    }
    s
}

/// Formats the canonical Multiplayer config ID (`mp-{board}-{hm}-{sk}-{cmd}{extra}-opt`).
#[must_use]
pub fn format_config_id(n: &NormalizedAxes<'_>) -> String {
    let hm_slug = if n.hazard_move == "stop" { "st" } else { "rc" };
    let sk_slug = format_sk_slug(n);
    let extra_slug = format_extra_slug(n);
    format!(
        "mp-{}-{hm_slug}-{sk_slug}-{}{extra_slug}-opt",
        n.board, n.command,
    )
}

impl CartesianSpace {
    /// Returns a `FeaturePlanSpec` v2 covering BOTH the active `SweepConfig` space AND any extra
    /// categorical values present in `wal_axes` (keeping `self`'s active first value as reference).
    #[must_use]
    pub fn expand_feature_plan_for_wal<'a>(
        &self,
        wal_axes: impl Iterator<Item = &'a RulesetAxes>,
    ) -> FeaturePlanSpec {
        let mut ex_boards = BTreeSet::new();
        let mut ex_hmoves = BTreeSet::new();
        let mut ex_fh = BTreeSet::new();
        let mut ex_gs = BTreeSet::new();
        let mut ex_lucks = BTreeSet::new();
        let mut ex_phils = BTreeSet::new();
        let mut ex_sks = BTreeSet::new();
        let mut ex_slots = BTreeSet::new();
        let mut ex_cmds = BTreeSet::new();
        let mut ex_st = BTreeSet::new();
        let mut ex_ca = BTreeSet::new();
        let mut ex_ch = BTreeSet::new();
        let mut ex_sh = BTreeSet::new();
        let mut ex_gr = BTreeSet::new();

        let ref_sk_obj = self.sk_combos.first();
        let ref_board = self.boards.first().map_or("open", |b| b.as_str());
        let ref_hmove = self.hmoves.first().map_or("stop", String::as_str);
        let ref_fh = self.fresh_hexes.first().map_or("off", String::as_str);
        let ref_gs = self
            .goal_swaps
            .first()
            .map_or("draw2-pick1", String::as_str);
        let ref_luck = ref_sk_obj.map_or("draw3-keep3", |s| s.luck.as_str());
        let ref_phil = ref_sk_obj.map_or("discard-blind-top", |s| s.philosophy.as_str());
        let ref_sk = ref_sk_obj.map_or("know-how|self-or-perim", |s| s.sk_key.as_str());
        let ref_slot = ref_sk_obj.map_or("know-how", |s| s.slot.as_str());
        let ref_cmd = self.cmds.first().map_or("hijack3", String::as_str);
        let ref_st = self
            .stealth_modes
            .first()
            .map_or("white-only", String::as_str);
        let ref_ca = self.charm_modes.first().map_or("flip-only", String::as_str);
        let ref_ch = self.chapters_modes.first().map_or("off", String::as_str);
        let ref_sh = self.side_hustle_modes.first().map_or("off", String::as_str);
        let ref_gr = self.greed_reinventions.first().map_or("on", String::as_str);

        let base = &self.feature_plan;
        for ax in wal_axes {
            let n = NormalizedAxes::from_axes(ax);
            push_extra(n.board, ref_board, &base.boards, &mut ex_boards);
            push_extra(n.hazard_move, ref_hmove, &base.hmoves, &mut ex_hmoves);
            push_extra(n.fresh_hex, ref_fh, &base.fresh_hexes, &mut ex_fh);
            push_extra(n.goal_swap, ref_gs, &base.goal_swaps, &mut ex_gs);
            push_extra(n.luck, ref_luck, &base.lucks, &mut ex_lucks);
            push_extra(
                n.philosophy_mode,
                ref_phil,
                &base.philosophies,
                &mut ex_phils,
            );
            push_extra(&n.sk_key(), ref_sk, &base.sks, &mut ex_sks);
            if n.sanctuary_slot != ref_slot {
                ex_slots.insert(n.sanctuary_slot.to_owned());
            }
            push_extra(n.command, ref_cmd, &base.cmds, &mut ex_cmds);
            push_extra(n.stealth_mode, ref_st, &base.stealth_modes, &mut ex_st);
            push_extra(n.charm_mode, ref_ca, &base.charm_modes, &mut ex_ca);
            push_extra(n.chapters_mode, ref_ch, &base.chapters_modes, &mut ex_ch);
            push_extra(
                n.side_hustle_mode,
                ref_sh,
                &base.side_hustle_modes,
                &mut ex_sh,
            );
            push_extra(
                n.greed_reinvention,
                ref_gr,
                &base.greed_reinventions,
                &mut ex_gr,
            );
        }

        let any_extra = [
            &ex_boards, &ex_hmoves, &ex_fh, &ex_gs, &ex_lucks, &ex_phils, &ex_sks, &ex_cmds,
            &ex_st, &ex_ca, &ex_ch, &ex_sh, &ex_gr,
        ]
        .iter()
        .any(|s| !s.is_empty());
        if !any_extra {
            return base.clone();
        }

        let active_slots = dedup_strings(
            &self
                .sk_combos
                .iter()
                .map(|s| s.slot.clone())
                .collect::<Vec<_>>(),
        );
        let mut slots_s: Vec<String> = active_slots.iter().skip(1).cloned().collect();
        for s in ex_slots {
            if !slots_s.iter().any(|x| x == &s) {
                slots_s.push(s);
            }
        }

        let boards = extend_domain(&base.boards, ex_boards);
        let hmoves = extend_domain(&base.hmoves, ex_hmoves);
        let fresh_hexes = extend_domain(&base.fresh_hexes, ex_fh);
        let goal_swaps = extend_domain(&base.goal_swaps, ex_gs);
        let lucks = extend_domain(&base.lucks, ex_lucks);
        let philosophies = extend_domain(&base.philosophies, ex_phils);
        let sks = extend_domain(&base.sks, ex_sks);
        let cmds = extend_domain(&base.cmds, ex_cmds);
        let stealth_modes = extend_domain(&base.stealth_modes, ex_st);
        let charm_modes = extend_domain(&base.charm_modes, ex_ca);
        let chapters_modes = extend_domain(&base.chapters_modes, ex_ch);
        let side_hustle_modes = extend_domain(&base.side_hustle_modes, ex_sh);
        let greed_reinventions = extend_domain(&base.greed_reinventions, ex_gr);

        build_feature_plan_spec(
            &FeaturePlanDomains {
                boards: &boards,
                hmoves: &hmoves,
                fresh_hexes: &fresh_hexes,
                goal_swaps: &goal_swaps,
                lucks: &lucks,
                philosophies: &philosophies,
                sks: &sks,
                slots: &slots_s,
                cmds: &cmds,
                stealth_modes: &stealth_modes,
                charm_modes: &charm_modes,
                chapters_modes: &chapters_modes,
                side_hustle_modes: &side_hustle_modes,
                greed_reinventions: &greed_reinventions,
            },
            self.target_range,
        )
    }

    #[must_use]
    pub fn canonical_sweep_config_for_meta(&self) -> SweepConfig {
        self.sweep_cfg.clone()
    }

    #[must_use]
    pub fn board_weights(&self) -> HashMap<BoardId, f64> {
        let mut out = HashMap::new();
        let has_open = self.boards.contains(&BoardId::Open);
        let pms: Vec<BoardId> = self
            .boards
            .iter()
            .copied()
            .filter(|&b| b != BoardId::Open)
            .collect();
        if has_open && !pms.is_empty() {
            let ow = self.sweep_cfg.sampler.open_weight.clamp(0.05, 0.95);
            out.insert(BoardId::Open, ow);
            let each = (1.0 - ow) / (pms.len() as f64);
            for b in pms {
                out.insert(b, each);
            }
        } else {
            let each = 1.0 / (self.boards.len().max(1) as f64);
            for &b in &self.boards {
                out.insert(b, each);
            }
        }
        out
    }

    pub fn try_make_config(&self, c: &GridConfigChoices<'_>) -> Result<GridConfig, String> {
        let mut targets_by_p = [0i16; 7];
        for (p, def) in [(2, 24), (3, 20), (4, 18), (5, 16), (6, 15)] {
            targets_by_p[p] = def.clamp(self.target_range.min, self.target_range.max);
        }
        let norm = c.normalized();
        let axes = norm.into_key_ruleset_axes();
        let id = format_config_id(&norm);
        let target_seg = "opt".to_owned();
        let key = full_key(&axes, &target_seg);
        let label = format_decoupled_label(&axes, c.board, &targets_by_p);
        let ruleset = try_build_ruleset_from_axes(&axes).map_err(|e| e.to_string())?;
        let sparse = eval_feature_sparse_avg(&self.feature_plan, &axes, &targets_by_p);
        Ok(GridConfig {
            idx: 0,
            id,
            key,
            label,
            board: c.board,
            ladder_id: target_seg.clone(),
            target_seg,
            targets_by_p,
            coherent: true,
            axes,
            ruleset,
            sparse,
        })
    }

    pub(super) fn make_config(&self, c: &GridConfigChoices<'_>) -> GridConfig {
        self.try_make_config(c)
            .unwrap_or_else(|e| unreachable!("validated CartesianSpace grid choice failed: {e}"))
    }

    #[must_use]
    pub fn decode_index(&self, board: BoardId, rem: usize) -> GridConfig {
        let mut coords = [0usize; MP_AXIS_COUNT];
        let per_board_rem = rem % self.per_board_total;
        let _ok = self
            .factor_space
            .decode_index_into(per_board_rem, &mut coords);

        self.make_config(&GridConfigChoices {
            board,
            hazard_move: &self.hmoves[coords[AXIS_HMOVE]],
            fresh_hex: &self.fresh_hexes[coords[AXIS_FRESH_HEX]],
            goal_swap: &self.goal_swaps[coords[AXIS_GOAL_SWAP]],
            sk: &self.sk_combos[coords[AXIS_SK]],
            command: &self.cmds[coords[AXIS_CMD]],
            stealth_mode: &self.stealth_modes[coords[AXIS_STEALTH]],
            charm_mode: &self.charm_modes[coords[AXIS_CHARM]],
            chapters_mode: &self.chapters_modes[coords[AXIS_CHAPTERS]],
            side_hustle_mode: &self.side_hustle_modes[coords[AXIS_SIDE_HUSTLE]],
            greed_reinvention: &self.greed_reinventions[coords[AXIS_GREED]],
        })
    }

    #[must_use]
    pub fn enumerate_all(&self) -> Vec<GridConfig> {
        let mut out = Vec::with_capacity(self.total_configs);
        for &bd in &self.boards {
            for i in 0..self.per_board_total {
                out.push(self.decode_index(bd, i));
            }
        }
        out
    }

    pub(super) fn resolve_axes_to_config(&self, ax: &RulesetAxes) -> Option<GridConfig> {
        let n = NormalizedAxes::from_axes(ax);
        let board = BoardId::from_str_opt(n.board)?;
        let sk_level = n.combo_key();
        let fs = &self.factor_space;
        let _board_idx = fs.lookup_level(AXIS_BOARD, n.board)?;
        let _hm_idx = fs.lookup_level(AXIS_HMOVE, n.hazard_move)?;
        let _fh_idx = fs.lookup_level(AXIS_FRESH_HEX, n.fresh_hex)?;
        let _gs_idx = fs.lookup_level(AXIS_GOAL_SWAP, n.goal_swap)?;
        let sk_idx = fs.lookup_level(AXIS_SK, &sk_level)?;
        let _cmd_idx = fs.lookup_level(AXIS_CMD, n.command)?;
        let _st_idx = fs.lookup_level(AXIS_STEALTH, n.stealth_mode)?;
        let _ca_idx = fs.lookup_level(AXIS_CHARM, n.charm_mode)?;
        let _ch_idx = fs.lookup_level(AXIS_CHAPTERS, n.chapters_mode)?;
        let _sh_idx = fs.lookup_level(AXIS_SIDE_HUSTLE, n.side_hustle_mode)?;
        let _gr_idx = fs.lookup_level(AXIS_GREED, n.greed_reinvention)?;
        self.try_make_config(&GridConfigChoices {
            board,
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
        })
        .ok()
    }

    #[must_use]
    pub fn parse_active_key(&self, key: &str) -> Option<GridConfig> {
        let axes = parse_config_key_axes(key)?;
        self.resolve_axes_to_config(&axes)
    }

    #[must_use]
    pub fn find_active_measured_configs<'a>(
        &self,
        rows: impl Iterator<Item = &'a LabRow>,
    ) -> Vec<GridConfig> {
        let mut out: HashMap<String, GridConfig> = HashMap::new();
        for row in rows {
            if row.games_per_match == 0 {
                continue;
            }
            if let Some(cfg) = self.resolve_axes_to_config(&row.axes) {
                out.entry(cfg.key.clone()).or_insert(cfg);
            }
        }
        out.into_values().collect()
    }
}
