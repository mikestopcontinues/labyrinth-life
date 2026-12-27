use super::features::{build_feature_plan_spec, eval_feature_sparse_avg};
use super::keys::{
    effective_chapters_mode, effective_creativity_mode, effective_deck_exhaustion,
    effective_faith_mode, effective_fresh_hex, effective_goal_swap, effective_greed_reinvention,
    effective_know_how, effective_last_lap_finale, effective_market_mode,
    effective_mid_stride_play, effective_move_steps, effective_power_use,
    effective_side_hustle_mode, effective_two_player_mode, format_decoupled_label, full_key,
    parse_config_key_axes,
};
use super::space_core::{CartesianSpace, dedup_strings};
use super::types::{
    BoardId, FeaturePlanDomains, FeaturePlanSpec, GridConfig, HazardVoidPair, SkCombo, SweepConfig,
};
use crate::row::LabRow;
use lablife_audience::{RulesetAxes, count_rules_weight, try_build_ruleset_from_axes};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, Copy)]
pub struct GridConfigChoices<'a> {
    pub board: BoardId,
    pub turn_order: &'a str,
    pub hv: &'a HazardVoidPair,
    pub hazard_move: &'a str,
    pub sk: &'a SkCombo,
    pub command: &'a str,
    pub deck_exhaustion: &'a str,
    pub move_steps: &'a str,
    pub power_use: &'a str,
    pub fresh_hex: &'a str,
    pub chapters_mode: &'a str,
    pub side_hustle_mode: &'a str,
    pub greed_reinvention: &'a str,
    pub last_lap_finale: &'a str,
    pub mid_stride_play: &'a str,
    pub faith_mode: &'a str,
    pub two_player_mode: &'a str,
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

impl CartesianSpace {
    /// Returns a `FeaturePlanSpec` v2 covering BOTH the active `SweepConfig` space AND any extra
    /// historical categorical values present in `wal_axes` (keeping `self`'s active first value
    /// as the zero-coded reference category so historical WAL cells never alias onto `axis[0]`).
    #[must_use]
    pub fn expand_feature_plan_for_wal<'a>(
        &self,
        wal_axes: impl Iterator<Item = &'a RulesetAxes>,
    ) -> FeaturePlanSpec {
        let mut ex_boards = BTreeSet::new();
        let mut ex_turns = BTreeSet::new();
        let mut ex_hazards = BTreeSet::new();
        let mut ex_voids = BTreeSet::new();
        let mut ex_hmoves = BTreeSet::new();
        let mut ex_lucks = BTreeSet::new();
        let mut ex_sks = BTreeSet::new();
        let mut ex_cmds = BTreeSet::new();
        let mut ex_decks = BTreeSet::new();
        let mut ex_ms = BTreeSet::new();
        let mut ex_pu = BTreeSet::new();
        let mut ex_fh = BTreeSet::new();
        let mut ex_gs = BTreeSet::new();
        let mut ex_slots = BTreeSet::new();
        let mut ex_mkt = BTreeSet::new();
        let mut ex_ch = BTreeSet::new();
        let mut ex_sh = BTreeSet::new();
        let mut ex_gr = BTreeSet::new();
        let mut ex_ll = BTreeSet::new();
        let mut ex_mid = BTreeSet::new();
        let mut ex_cr = BTreeSet::new();
        let mut ex_fa = BTreeSet::new();
        let mut ex_tp = BTreeSet::new();

        let ref_board = self.boards.first().map_or("open", |b| b.as_str());
        let ref_turn = self.turns.first().map_or("choice", String::as_str);
        let ref_hv = self.hazard_void_pairs.first();
        let ref_hazard = ref_hv.map_or("physical-only", |p| p.hazards.as_str());
        let ref_void = ref_hv.map_or("optional-swap", |p| p.void_rule.as_str());
        let ref_gs = ref_hv.map_or("blind-top", |p| p.goal_swap.as_str());
        let ref_mkt = ref_hv.map_or("blind-deck", |p| p.market_mode.as_str());
        let ref_cr = ref_hv.map_or("board-only", |p| p.creativity_mode.as_str());
        let ref_hmove = self.hmoves.first().map_or("ricochet", String::as_str);
        let ref_sk_obj = self.sk_combos.first();
        let ref_luck = ref_sk_obj.map_or("draw2-keep3", |s| s.luck.as_str());
        let ref_sk = ref_sk_obj.map_or("know-how|self-and-perim|", |s| s.sk_key.as_str());
        let ref_slot = ref_sk_obj.map_or("know-how", |s| s.slot.as_str());
        let ref_cmd = self.cmds.first().map_or("canon5", String::as_str);
        let ref_deck = self.decks.first().map_or("reshuffle", String::as_str);
        let ref_ms = self.move_steps.first().map_or("5", String::as_str);
        let ref_pu = self.power_uses.first().map_or("mandatory", String::as_str);
        let ref_fh = self.fresh_hexes.first().map_or("off", String::as_str);
        let ref_ch = self.chapters_modes.first().map_or("off", String::as_str);
        let ref_sh = self.side_hustle_modes.first().map_or("off", String::as_str);
        let ref_gr = self.greed_reinventions.first().map_or("off", String::as_str);
        let ref_ll = self.last_lap_finales.first().map_or("off", String::as_str);
        let ref_mid = self.mid_stride_plays.first().map_or("off", String::as_str);
        let ref_fa = self
            .faith_modes
            .first()
            .map_or("own-goal-only", String::as_str);
        let ref_tp = self
            .two_player_modes
            .first()
            .map_or("standard", String::as_str);

        let base = &self.feature_plan;
        for ax in wal_axes {
            push_extra(&ax.board, ref_board, &base.boards, &mut ex_boards);
            push_extra(&ax.turn_order, ref_turn, &base.turns, &mut ex_turns);
            push_extra(&ax.hazards, ref_hazard, &base.hazards, &mut ex_hazards);
            push_extra(&ax.void_rule, ref_void, &base.voids, &mut ex_voids);
            push_extra(&ax.hazard_move, ref_hmove, &base.hmoves, &mut ex_hmoves);
            push_extra(&ax.luck, ref_luck, &base.lucks, &mut ex_lucks);
            let sk_key = format!(
                "{}|{}|{}",
                ax.sanctuary_slot,
                ax.sanctuary_mode,
                effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
            );
            push_extra(&sk_key, ref_sk, &base.sks, &mut ex_sks);
            if ax.sanctuary_slot != ref_slot {
                ex_slots.insert(ax.sanctuary_slot.clone());
            }
            push_extra(&ax.command, ref_cmd, &base.cmds, &mut ex_cmds);
            push_extra(
                effective_deck_exhaustion(&ax.deck_exhaustion),
                ref_deck,
                &base.decks,
                &mut ex_decks,
            );
            push_extra(
                effective_move_steps(&ax.move_steps),
                ref_ms,
                &base.move_steps,
                &mut ex_ms,
            );
            push_extra(
                effective_power_use(&ax.power_use),
                ref_pu,
                &base.power_uses,
                &mut ex_pu,
            );
            push_extra(
                effective_fresh_hex(&ax.fresh_hex),
                ref_fh,
                &base.fresh_hexes,
                &mut ex_fh,
            );
            push_extra(
                effective_goal_swap(&ax.void_rule, &ax.goal_swap),
                ref_gs,
                &base.goal_swaps,
                &mut ex_gs,
            );
            let mkt = effective_market_mode(&ax.market_mode);
            push_extra(mkt, ref_mkt, &base.market_modes, &mut ex_mkt);
            push_extra(
                effective_chapters_mode(&ax.chapters_mode),
                ref_ch,
                &base.chapters_modes,
                &mut ex_ch,
            );
            push_extra(
                effective_side_hustle_mode(&ax.side_hustle_mode),
                ref_sh,
                &base.side_hustle_modes,
                &mut ex_sh,
            );
            push_extra(
                effective_greed_reinvention(&ax.greed_reinvention),
                ref_gr,
                &base.greed_reinventions,
                &mut ex_gr,
            );
            push_extra(
                effective_last_lap_finale(&ax.last_lap_finale),
                ref_ll,
                &base.last_lap_finales,
                &mut ex_ll,
            );
            push_extra(
                effective_mid_stride_play(&ax.mid_stride_play),
                ref_mid,
                &base.mid_stride_plays,
                &mut ex_mid,
            );
            push_extra(
                effective_creativity_mode(mkt, &ax.creativity_mode),
                ref_cr,
                &base.creativity_modes,
                &mut ex_cr,
            );
            push_extra(
                effective_faith_mode(&ax.faith_mode),
                ref_fa,
                &base.faith_modes,
                &mut ex_fa,
            );
            push_extra(
                effective_two_player_mode(&ax.two_player_mode),
                ref_tp,
                &base.two_player_modes,
                &mut ex_tp,
            );
        }

        let any_extra = [
            &ex_boards, &ex_turns, &ex_hazards, &ex_voids, &ex_hmoves, &ex_lucks, &ex_sks,
            &ex_cmds, &ex_decks, &ex_ms, &ex_pu, &ex_fh, &ex_gs, &ex_mkt, &ex_ch, &ex_sh, &ex_gr,
            &ex_ll, &ex_mid, &ex_cr, &ex_fa, &ex_tp,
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
        let turns = extend_domain(&base.turns, ex_turns);
        let hazards = extend_domain(&base.hazards, ex_hazards);
        let voids = extend_domain(&base.voids, ex_voids);
        let hmoves = extend_domain(&base.hmoves, ex_hmoves);
        let lucks = extend_domain(&base.lucks, ex_lucks);
        let sks = extend_domain(&base.sks, ex_sks);
        let cmds = extend_domain(&base.cmds, ex_cmds);
        let decks = extend_domain(&base.decks, ex_decks);
        let move_steps = extend_domain(&base.move_steps, ex_ms);
        let power_uses = extend_domain(&base.power_uses, ex_pu);
        let fresh_hexes = extend_domain(&base.fresh_hexes, ex_fh);
        let goal_swaps = extend_domain(&base.goal_swaps, ex_gs);
        let market_modes = extend_domain(&base.market_modes, ex_mkt);
        let chapters_modes = extend_domain(&base.chapters_modes, ex_ch);
        let side_hustle_modes = extend_domain(&base.side_hustle_modes, ex_sh);
        let greed_reinventions = extend_domain(&base.greed_reinventions, ex_gr);
        let last_lap_finales = extend_domain(&base.last_lap_finales, ex_ll);
        let mid_stride_plays = extend_domain(&base.mid_stride_plays, ex_mid);
        let creativity_modes = extend_domain(&base.creativity_modes, ex_cr);
        let faith_modes = extend_domain(&base.faith_modes, ex_fa);
        let two_player_modes = extend_domain(&base.two_player_modes, ex_tp);

        build_feature_plan_spec(
            &FeaturePlanDomains {
                boards: &boards,
                turns: &turns,
                hazards: &hazards,
                voids: &voids,
                hmoves: &hmoves,
                lucks: &lucks,
                sks: &sks,
                cmds: &cmds,
                decks: &decks,
                move_steps: &move_steps,
                power_uses: &power_uses,
                fresh_hexes: &fresh_hexes,
                goal_swaps: &goal_swaps,
                slots: &slots_s,
                market_modes: &market_modes,
                chapters_modes: &chapters_modes,
                side_hustle_modes: &side_hustle_modes,
                greed_reinventions: &greed_reinventions,
                last_lap_finales: &last_lap_finales,
                mid_stride_plays: &mid_stride_plays,
                creativity_modes: &creativity_modes,
                faith_modes: &faith_modes,
                two_player_modes: &two_player_modes,
            },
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

    pub fn try_make_config(&self, c: &GridConfigChoices<'_>) -> Result<GridConfig, String> {
        let mut targets_by_p = [0i16; 7];
        for (p, def) in [(2, 24), (3, 20), (4, 18), (5, 16), (6, 15)] {
            targets_by_p[p] = def.clamp(self.target_range.min, self.target_range.max);
        }
        let eff_deck = effective_deck_exhaustion(c.deck_exhaustion);
        let eff_ms = effective_move_steps(c.move_steps);
        let eff_pu = effective_power_use(c.power_use);
        let eff_fh = effective_fresh_hex(c.fresh_hex);
        let eff_gs = effective_goal_swap(&c.hv.void_rule, &c.hv.goal_swap);
        let eff_mkt = effective_market_mode(&c.hv.market_mode);
        let eff_ch = effective_chapters_mode(c.chapters_mode);
        let eff_sh = effective_side_hustle_mode(c.side_hustle_mode);
        let eff_gr = effective_greed_reinvention(c.greed_reinvention);
        let eff_ll = effective_last_lap_finale(c.last_lap_finale);
        let eff_mid = effective_mid_stride_play(c.mid_stride_play);
        let eff_cr = effective_creativity_mode(eff_mkt, &c.hv.creativity_mode);
        let eff_fa = effective_faith_mode(c.faith_mode);
        let eff_tp = effective_two_player_mode(c.two_player_mode);
        let mut axes = RulesetAxes {
            board: c.board.as_str().to_owned(),
            turn_order: c.turn_order.to_owned(),
            hazards: c.hv.hazards.clone(),
            void_rule: c.hv.void_rule.clone(),
            hazard_move: c.hazard_move.to_owned(),
            luck: c.sk.luck.clone(),
            sanctuary_slot: c.sk.slot.clone(),
            sanctuary_mode: c.sk.mode.clone(),
            command: c.command.to_owned(),
            rules_weight: 0,
            know_how_override: c.sk.kh_ov.clone(),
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
            market_mode: eff_mkt.to_owned(),
            chapters_mode: eff_ch.to_owned(),
            side_hustle_mode: eff_sh.to_owned(),
            greed_reinvention: eff_gr.to_owned(),
            last_lap_finale: eff_ll.to_owned(),
            mid_stride_play: eff_mid.to_owned(),
            creativity_mode: eff_cr.to_owned(),
            faith_mode: eff_fa.to_owned(),
            two_player_mode: eff_tp.to_owned(),
        };
        axes.rules_weight = count_rules_weight(&axes);

        let v_slug = if c.hv.void_rule == "optional-swap" {
            "os"
        } else {
            "ar"
        };
        let hm_slug = match c.hazard_move {
            "stop" => "st",
            "ricochet" => "rc",
            _ => "rw",
        };
        let mut extra_slug = String::new();
        if eff_deck == "no-reshuffle-sd" {
            extra_slug.push_str("-nosd");
        }
        if eff_pu == "optional" {
            extra_slug.push_str("-optp");
        }
        match eff_fh {
            "once-per-turn" => extra_slug.push_str("-fh1"),
            "exclude-turn-start" => extra_slug.push_str("-fhx"),
            _ => {}
        }
        match eff_gs {
            "draw2-pick1" => extra_slug.push_str("-gd2"),
            "crossroads3" => extra_slug.push_str("-gc3"),
            _ => {}
        }
        match eff_mkt {
            "open-2" => extra_slug.push_str("-m2"),
            "open-3" => extra_slug.push_str("-m3"),
            _ => {}
        }
        match eff_ch {
            "midlife-50" => extra_slug.push_str("-c50"),
            "late-twist-66" => extra_slug.push_str("-c66"),
            "three-act-33-66" => extra_slug.push_str("-c33"),
            _ => {}
        }
        match eff_sh {
            "luck-only" => extra_slug.push_str("-shl"),
            "know-how-only" => extra_slug.push_str("-shk"),
            "greed-only" => extra_slug.push_str("-shg"),
            _ => {}
        }
        if eff_gr == "on" {
            extra_slug.push_str("-gr");
        }
        if eff_ll == "on" {
            extra_slug.push_str("-ll");
        }
        if eff_mid == "on" {
            extra_slug.push_str("-ms");
        }
        if eff_cr == "board-or-market" {
            extra_slug.push_str("-crm");
        }
        if eff_fa == "table-goal-fallback" {
            extra_slug.push_str("-fat");
        }
        match eff_tp {
            "twin-explorers-min" => extra_slug.push_str("-twm"),
            "twin-explorers-sum" => extra_slug.push_str("-tws"),
            _ => {}
        }

        let id = format!(
            "mp-{}-{}-{}-{v_slug}-{hm_slug}-{}-{}{extra_slug}-opt",
            c.board.as_str(),
            c.turn_order,
            c.hv.hazards,
            c.sk.slug,
            c.command,
        );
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
            coherent: c.hv.coherent,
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
    pub fn decode_index(&self, board: BoardId, mut rem: usize) -> GridConfig {
        let mut take = |len: usize| -> usize {
            let i = rem % len;
            rem /= len;
            i
        };
        let i_tp = take(self.two_player_modes.len());
        let i_fa = take(self.faith_modes.len());
        let i_mid = take(self.mid_stride_plays.len());
        let i_ll = take(self.last_lap_finales.len());
        let i_gr = take(self.greed_reinventions.len());
        let i_sh = take(self.side_hustle_modes.len());
        let i_ch = take(self.chapters_modes.len());
        let i_fh = take(self.fresh_hexes.len());
        let i_pu = take(self.power_uses.len());
        let i_ms = take(self.move_steps.len());
        let i_deck = take(self.decks.len());
        let i_cmd = take(self.cmds.len());
        let i_sk = take(self.sk_combos.len());
        let i_hm = take(self.hmoves.len());
        let i_hv = take(self.hazard_void_pairs.len());
        let i_turn = take(self.turns.len());

        self.make_config(&GridConfigChoices {
            board,
            turn_order: &self.turns[i_turn],
            hv: &self.hazard_void_pairs[i_hv],
            hazard_move: &self.hmoves[i_hm],
            sk: &self.sk_combos[i_sk],
            command: &self.cmds[i_cmd],
            deck_exhaustion: &self.decks[i_deck],
            move_steps: &self.move_steps[i_ms],
            power_use: &self.power_uses[i_pu],
            fresh_hex: &self.fresh_hexes[i_fh],
            chapters_mode: &self.chapters_modes[i_ch],
            side_hustle_mode: &self.side_hustle_modes[i_sh],
            greed_reinvention: &self.greed_reinventions[i_gr],
            last_lap_finale: &self.last_lap_finales[i_ll],
            mid_stride_play: &self.mid_stride_plays[i_mid],
            faith_mode: &self.faith_modes[i_fa],
            two_player_mode: &self.two_player_modes[i_tp],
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
        let board = BoardId::from_str_opt(&ax.board)?;
        if !self.board_set.contains(&board) || !self.turn_set.contains(&ax.turn_order) {
            return None;
        }
        let eff_gs = effective_goal_swap(&ax.void_rule, &ax.goal_swap);
        let eff_mkt = effective_market_mode(&ax.market_mode);
        let eff_cr = effective_creativity_mode(eff_mkt, &ax.creativity_mode);
        let hv_idx = *self.hv_map.get(&(
            ax.hazards.clone(),
            ax.void_rule.clone(),
            eff_gs.to_owned(),
            eff_mkt.to_owned(),
            eff_cr.to_owned(),
        ))?;
        if !self.hm_set.contains(&ax.hazard_move) || !self.cmd_set.contains(&ax.command) {
            return None;
        }
        let combo_key = format!(
            "{}|{}|{}|{}",
            ax.luck,
            ax.sanctuary_slot,
            ax.sanctuary_mode,
            effective_know_how(&ax.sanctuary_slot, &ax.know_how_override)
        );
        let sk_idx = *self.sk_by_key.get(&combo_key)?;
        let eff_deck = effective_deck_exhaustion(&ax.deck_exhaustion);
        let eff_ms = effective_move_steps(&ax.move_steps);
        let eff_pu = effective_power_use(&ax.power_use);
        let eff_fh = effective_fresh_hex(&ax.fresh_hex);
        let eff_ch = effective_chapters_mode(&ax.chapters_mode);
        let eff_sh = effective_side_hustle_mode(&ax.side_hustle_mode);
        let eff_gr = effective_greed_reinvention(&ax.greed_reinvention);
        let eff_ll = effective_last_lap_finale(&ax.last_lap_finale);
        let eff_mid = effective_mid_stride_play(&ax.mid_stride_play);
        let eff_fa = effective_faith_mode(&ax.faith_mode);
        let eff_tp = effective_two_player_mode(&ax.two_player_mode);
        if !self.deck_set.contains(eff_deck)
            || !self.ms_set.contains(eff_ms)
            || !self.pu_set.contains(eff_pu)
            || !self.fh_set.contains(eff_fh)
            || !self.ch_set.contains(eff_ch)
            || !self.sh_set.contains(eff_sh)
            || !self.gr_set.contains(eff_gr)
            || !self.ll_set.contains(eff_ll)
            || !self.mid_set.contains(eff_mid)
            || !self.fa_set.contains(eff_fa)
            || !self.tp_set.contains(eff_tp)
        {
            return None;
        }
        self.try_make_config(&GridConfigChoices {
            board,
            turn_order: &ax.turn_order,
            hv: &self.hazard_void_pairs[hv_idx],
            hazard_move: &ax.hazard_move,
            sk: &self.sk_combos[sk_idx],
            command: &ax.command,
            deck_exhaustion: eff_deck,
            move_steps: eff_ms,
            power_use: eff_pu,
            fresh_hex: eff_fh,
            chapters_mode: eff_ch,
            side_hustle_mode: eff_sh,
            greed_reinvention: eff_gr,
            last_lap_finale: eff_ll,
            mid_stride_play: eff_mid,
            faith_mode: eff_fa,
            two_player_mode: eff_tp,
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
