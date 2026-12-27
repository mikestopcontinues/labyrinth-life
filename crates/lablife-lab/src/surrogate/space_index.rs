use super::features::{build_feature_plan_spec, eval_feature_sparse_avg};
use super::keys::{
    effective_deck_exhaustion, effective_fresh_hex, effective_goal_swap, effective_know_how,
    effective_move_steps, effective_power_use, format_decoupled_label, full_key,
};
use super::space_core::{CartesianSpace, dedup_strings};
use super::types::{BoardId, FeaturePlanSpec, GridConfig, HazardVoidPair, SkCombo, SweepConfig};
use crate::row::LabRow;
use lablife_audience::{RulesetAxes, count_rules_weight, try_build_ruleset_from_axes};
use lablife_core::RulesetConfig;
use std::collections::HashMap;

fn build_ruleset_from_axes(axes: &RulesetAxes) -> RulesetConfig {
    try_build_ruleset_from_axes(axes).unwrap_or_else(|e| panic!("{e}"))
}

impl CartesianSpace {

    /// Returns a `FeaturePlanSpec` v2 covering BOTH the active `SweepConfig` space AND any extra
    /// historical categorical values present in `wal_axes` (always keeping `self`'s active first
    /// value as the zero-coded reference category so historical WAL cells NEVER alias onto `axis[0]`).
    #[must_use]
    pub fn expand_feature_plan_for_wal<'a>(
        &self,
        wal_axes: impl Iterator<Item = &'a RulesetAxes>,
    ) -> FeaturePlanSpec {
        let mut extra_boards: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_turns: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_hazards: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_voids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_hmoves: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_lucks: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_sks: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_cmds: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_decks: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_ms: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_pu: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_fh: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_gs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut extra_slots: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

        let ref_board = self.boards.first().map_or("open", |b| b.as_str());
        let ref_turn = self.turns.first().map_or("choice", String::as_str);
        let ref_hazard = self
            .hazard_void_pairs
            .first()
            .map_or("physical-only", |p| p.hazards.as_str());
        let ref_void = self
            .hazard_void_pairs
            .first()
            .map_or("optional-swap", |p| p.void_rule.as_str());
        let ref_gs = self
            .hazard_void_pairs
            .first()
            .map_or("blind-top", |p| p.goal_swap.as_str());
        let ref_hmove = self.hmoves.first().map_or("ricochet", String::as_str);
        let ref_luck = self.lucks.first().map_or("draw2-keep3", String::as_str);
        let ref_sk = self
            .sk_combos
            .first()
            .map_or("know-how|self-and-perim|", |s| s.sk_key.as_str());
        let ref_slot = self
            .sk_combos
            .first()
            .map_or("know-how", |s| s.slot.as_str());
        let ref_cmd = self.cmds.first().map_or("canon5", String::as_str);
        let ref_deck = self.decks.first().map_or("reshuffle", String::as_str);
        let ref_ms = self.move_steps.first().map_or("5", String::as_str);
        let ref_pu = self.power_uses.first().map_or("mandatory", String::as_str);
        let ref_fh = self.fresh_hexes.first().map_or("off", String::as_str);

        let base = &self.feature_plan;
        for ax in wal_axes {
            if ax.board != ref_board && !base.boards.iter().any(|s| s == &ax.board) {
                extra_boards.insert(ax.board.clone());
            }
            if ax.turn_order != ref_turn && !base.turns.iter().any(|s| s == &ax.turn_order) {
                extra_turns.insert(ax.turn_order.clone());
            }
            if ax.hazards != ref_hazard && !base.hazards.iter().any(|s| s == &ax.hazards) {
                extra_hazards.insert(ax.hazards.clone());
            }
            if ax.void_rule != ref_void && !base.voids.iter().any(|s| s == &ax.void_rule) {
                extra_voids.insert(ax.void_rule.clone());
            }
            if ax.hazard_move != ref_hmove && !base.hmoves.iter().any(|s| s == &ax.hazard_move) {
                extra_hmoves.insert(ax.hazard_move.clone());
            }
            if ax.luck != ref_luck && !base.lucks.iter().any(|s| s == &ax.luck) {
                extra_lucks.insert(ax.luck.clone());
            }
            let sk_key = format!(
                "{}|{}|{}",
                ax.sanctuary_slot,
                ax.sanctuary_mode,
                effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
            );
            if sk_key != ref_sk && !base.sks.iter().any(|s| s == &sk_key) {
                extra_sks.insert(sk_key);
            }
            if ax.sanctuary_slot != ref_slot {
                extra_slots.insert(ax.sanctuary_slot.clone());
            }
            if ax.command != ref_cmd && !base.cmds.iter().any(|s| s == &ax.command) {
                extra_cmds.insert(ax.command.clone());
            }
            let deck_key = effective_deck_exhaustion(&ax.deck_exhaustion);
            if deck_key != ref_deck && !base.decks.iter().any(|s| s == deck_key) {
                extra_decks.insert(deck_key.to_owned());
            }
            let ms_key = effective_move_steps(&ax.move_steps);
            if ms_key != ref_ms && !base.move_steps.iter().any(|s| s == ms_key) {
                extra_ms.insert(ms_key.to_owned());
            }
            let pu_key = effective_power_use(&ax.power_use);
            if pu_key != ref_pu && !base.power_uses.iter().any(|s| s == pu_key) {
                extra_pu.insert(pu_key.to_owned());
            }
            let fh_key = effective_fresh_hex(&ax.fresh_hex);
            if fh_key != ref_fh && !base.fresh_hexes.iter().any(|s| s == fh_key) {
                extra_fh.insert(fh_key.to_owned());
            }
            let gs_key = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
            if gs_key != ref_gs && !base.goal_swaps.iter().any(|s| s == gs_key) {
                extra_gs.insert(gs_key.to_owned());
            }
        }

        if extra_boards.is_empty()
            && extra_turns.is_empty()
            && extra_hazards.is_empty()
            && extra_voids.is_empty()
            && extra_hmoves.is_empty()
            && extra_lucks.is_empty()
            && extra_sks.is_empty()
            && extra_cmds.is_empty()
            && extra_decks.is_empty()
            && extra_ms.is_empty()
            && extra_pu.is_empty()
            && extra_fh.is_empty()
            && extra_gs.is_empty()
        {
            return base.clone();
        }

        let extend = |active: &[String], extra: std::collections::BTreeSet<String>| -> Vec<String> {
            let mut out = active.to_vec();
            out.extend(extra);
            out
        };
        let active_slots = dedup_strings(
            &self
                .sk_combos
                .iter()
                .map(|s| s.slot.clone())
                .collect::<Vec<_>>(),
        );
        let mut slots_s: Vec<String> = active_slots.iter().skip(1).cloned().collect();
        for s in extra_slots {
            if !slots_s.iter().any(|x| x == &s) {
                slots_s.push(s);
            }
        }

        build_feature_plan_spec(
            &extend(&base.boards, extra_boards),
            &extend(&base.turns, extra_turns),
            &extend(&base.hazards, extra_hazards),
            &extend(&base.voids, extra_voids),
            &extend(&base.hmoves, extra_hmoves),
            &extend(&base.lucks, extra_lucks),
            &extend(&base.sks, extra_sks),
            &extend(&base.cmds, extra_cmds),
            &extend(&base.decks, extra_decks),
            &extend(&base.move_steps, extra_ms),
            &extend(&base.power_uses, extra_pu),
            &extend(&base.fresh_hexes, extra_fh),
            &extend(&base.goal_swaps, extra_gs),
            &slots_s,
            self.target_range,
        )
    }

    #[must_use]
    pub fn canonical_sweep_config_for_meta(&self) -> SweepConfig {
        let mut cfg = self.sweep_cfg.clone();
        cfg.axes.deck_exhaustion = dedup_strings(
            &cfg.axes
                .deck_exhaustion
                .iter()
                .map(|d| effective_deck_exhaustion(d).to_owned())
                .collect::<Vec<_>>(),
        );
        cfg.axes.target_ladders.clear();
        cfg.target_ladders.clear();
        cfg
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

    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn make_config(
        &self,
        board: BoardId,
        turn_order: &str,
        hv: &HazardVoidPair,
        hazard_move: &str,
        luck: &str,
        sk: &SkCombo,
        command: &str,
        deck_exhaustion: &str,
        move_steps: &str,
        power_use: &str,
        fresh_hex: &str,
    ) -> GridConfig {
        let mut targets_by_p = [0i16; 7];
        for (p, def) in [(2, 24), (3, 20), (4, 18), (5, 16), (6, 15)] {
            targets_by_p[p] = def.clamp(self.target_range.min, self.target_range.max);
        }
        let eff_deck = effective_deck_exhaustion(deck_exhaustion);
        let eff_ms = effective_move_steps(move_steps);
        let eff_pu = effective_power_use(power_use);
        let eff_fh = effective_fresh_hex(fresh_hex);
        let eff_gs = effective_goal_swap(&hv.void_rule, &hv.goal_swap);
        let mut axes = RulesetAxes {
            board: board.as_str().to_owned(),
            turn_order: turn_order.to_owned(),
            hazards: hv.hazards.clone(),
            void_rule: hv.void_rule.clone(),
            hazard_move: hazard_move.to_owned(),
            luck: luck.to_owned(),
            sanctuary_slot: sk.slot.clone(),
            sanctuary_mode: sk.mode.clone(),
            command: command.to_owned(),
            rules_weight: 0,
            know_how_override: sk.kh_ov.clone(),
            target_offset: 0,
            deck_exhaustion: if eff_deck == "no-reshuffle-sd" {
                "no-reshuffle-sd".to_owned()
            } else {
                String::new()
            },
            move_steps: eff_ms.to_owned(),
            power_use: eff_pu.to_owned(),
            fresh_hex: eff_fh.to_owned(),
            goal_swap: eff_gs.to_owned(),
        };
        axes.rules_weight = count_rules_weight(&axes);

        let v_slug = if hv.void_rule == "optional-swap" {
            "os"
        } else {
            "ar"
        };
        let hm_slug = match hazard_move {
            "stop" => "st",
            "ricochet" => "rc",
            _ => "rw",
        };
        let lk_slug = match luck {
            "draw3-keep3" => "d3",
            "draw2-keep3" => "d2",
            "top-deck-power" => "td",
            _ => "rh",
        };
        let nosd = if eff_deck == "no-reshuffle-sd" {
            "-nosd"
        } else {
            ""
        };
        let ms_slug = if eff_ms == "5" { "" } else { eff_ms };
        let ms_part = if ms_slug.is_empty() {
            String::new()
        } else {
            format!("-s{ms_slug}")
        };
        let pu_part = if eff_pu == "optional" { "-optp" } else { "" };
        let fh_part = match eff_fh {
            "once-per-turn" => "-fh1",
            "exclude-turn-start" => "-fhx",
            _ => "",
        };
        let gs_part = match eff_gs {
            "draw2-pick1" => "-gd2",
            "crossroads3" => "-gc3",
            _ => "",
        };
        let id = format!(
            "v10-{}-{turn_order}-{}-{v_slug}-{hm_slug}-{lk_slug}-{}-{command}{nosd}{ms_part}{pu_part}{fh_part}{gs_part}-opt",
            board.as_str(),
            hv.hazards,
            sk.slug,
        );
        let target_seg = "opt".to_owned();
        let key = full_key(&axes, &target_seg);
        let label = format_decoupled_label(&axes, board, &targets_by_p);
        let ruleset = build_ruleset_from_axes(&axes);
        let sparse = eval_feature_sparse_avg(&self.feature_plan, &axes, &targets_by_p);
        GridConfig {
            idx: 0,
            id,
            key,
            label,
            board,
            ladder_id: target_seg.clone(),
            target_seg,
            targets_by_p,
            coherent: hv.coherent,
            axes,
            ruleset,
            sparse,
        }
    }

    #[must_use]
    pub fn decode_index(&self, board: BoardId, mut rem: usize) -> GridConfig {
        let i_fh = rem % self.fresh_hexes.len();
        rem /= self.fresh_hexes.len();
        let i_pu = rem % self.power_uses.len();
        rem /= self.power_uses.len();
        let i_ms = rem % self.move_steps.len();
        rem /= self.move_steps.len();
        let i_deck = rem % self.decks.len();
        rem /= self.decks.len();
        let i_cmd = rem % self.cmds.len();
        rem /= self.cmds.len();
        let i_sk = rem % self.sk_combos.len();
        rem /= self.sk_combos.len();
        let i_luck = rem % self.lucks.len();
        rem /= self.lucks.len();
        let i_hm = rem % self.hmoves.len();
        rem /= self.hmoves.len();
        let i_hv = rem % self.hazard_void_pairs.len();
        rem /= self.hazard_void_pairs.len();
        let i_turn = rem % self.turns.len();

        self.make_config(
            board,
            &self.turns[i_turn],
            &self.hazard_void_pairs[i_hv],
            &self.hmoves[i_hm],
            &self.lucks[i_luck],
            &self.sk_combos[i_sk],
            &self.cmds[i_cmd],
            &self.decks[i_deck],
            &self.move_steps[i_ms],
            &self.power_uses[i_pu],
            &self.fresh_hexes[i_fh],
        )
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

    #[must_use]
    pub fn parse_active_key(&self, key: &str) -> Option<GridConfig> {
        let segs: Vec<&str> = key.split('|').collect();
        if segs.len() != 12 && segs.len() != 16 {
            return None;
        }
        let board = BoardId::from_str_opt(segs[0])?;
        if !self.board_set.contains(&board) || !self.turn_set.contains(segs[1]) {
            return None;
        }
        let (ms_raw, pu_raw, fh_raw, gs_raw) = if segs.len() == 16 {
            (segs[11], segs[12], segs[13], segs[14])
        } else {
            ("5", "mandatory", "off", "blind-top")
        };
        let eff_ms = effective_move_steps(ms_raw);
        let eff_pu = effective_power_use(pu_raw);
        let eff_fh = effective_fresh_hex(fh_raw);
        let eff_gs = effective_goal_swap(segs[3], gs_raw);
        let hv_idx = *self
            .hv_map
            .get(&(segs[2].to_owned(), segs[3].to_owned(), eff_gs.to_owned()))?;
        if !self.hm_set.contains(segs[4]) || !self.luck_set.contains(segs[5]) {
            return None;
        }
        let sk_key = format!(
            "{}|{}|{}",
            segs[6],
            segs[7],
            effective_know_how(segs[6], segs[9])
        );
        let sk_idx = *self.sk_by_key.get(&sk_key)?;
        if !self.cmd_set.contains(segs[8]) {
            return None;
        }
        let eff_deck = effective_deck_exhaustion(segs[10]);
        if !self.deck_set.contains(eff_deck)
            || !self.ms_set.contains(eff_ms)
            || !self.pu_set.contains(eff_pu)
            || !self.fh_set.contains(eff_fh)
        {
            return None;
        }
        Some(self.make_config(
            board,
            segs[1],
            &self.hazard_void_pairs[hv_idx],
            segs[4],
            segs[5],
            &self.sk_combos[sk_idx],
            segs[8],
            eff_deck,
            eff_ms,
            eff_pu,
            eff_fh,
        ))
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
            let ax = &row.axes;
            let Some(board) = BoardId::from_str_opt(&ax.board) else {
                continue;
            };
            if !self.board_set.contains(&board) || !self.turn_set.contains(&ax.turn_order) {
                continue;
            }
            let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
            let Some(&hv_idx) = self.hv_map.get(&(
                ax.hazards.clone(),
                ax.void_rule.clone(),
                eff_gs.to_owned(),
            )) else {
                continue;
            };
            if !self.hm_set.contains(&ax.hazard_move) || !self.luck_set.contains(&ax.luck) {
                continue;
            }
            let sk_key = format!(
                "{}|{}|{}",
                ax.sanctuary_slot,
                ax.sanctuary_mode,
                effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
            );
            let Some(&sk_idx) = self.sk_by_key.get(&sk_key) else {
                continue;
            };
            if !self.cmd_set.contains(&ax.command) {
                continue;
            }
            let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);
            let eff_ms = effective_move_steps(&ax.move_steps);
            let eff_pu = effective_power_use(&ax.power_use);
            let eff_fh = effective_fresh_hex(&ax.fresh_hex);
            if !self.deck_set.contains(eff_deck)
                || !self.ms_set.contains(eff_ms)
                || !self.pu_set.contains(eff_pu)
                || !self.fh_set.contains(eff_fh)
            {
                continue;
            }
            let cfg = self.make_config(
                board,
                &ax.turn_order,
                &self.hazard_void_pairs[hv_idx],
                &ax.hazard_move,
                &ax.luck,
                &self.sk_combos[sk_idx],
                &ax.command,
                eff_deck,
                eff_ms,
                eff_pu,
                eff_fh,
            );
            out.entry(cfg.key.clone()).or_insert(cfg);
        }
        out.into_values().collect()
    }
}
