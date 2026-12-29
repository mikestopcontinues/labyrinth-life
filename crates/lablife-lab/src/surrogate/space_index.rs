use super::features::{build_feature_plan_spec, eval_feature_sparse_avg};
use super::keys::{
    NormalizedAxes, effective_chapters_mode, effective_creativity_mode, effective_deck_exhaustion,
    effective_faith_mode, effective_fresh_hex, effective_goal_swap, effective_greed_reinvention,
    effective_last_lap_finale, effective_market_mode, effective_mid_stride_play,
    effective_move_steps, effective_power_use, effective_side_hustle_mode,
    effective_two_player_mode, format_decoupled_label, full_key, parse_config_key_axes,
};
use super::space_core::{
    AXIS_BOARD, AXIS_CHAPTERS, AXIS_CMD, AXIS_DECK, AXIS_FAITH, AXIS_FRESH_HEX, AXIS_GREED,
    AXIS_HMOVE, AXIS_HV, AXIS_LAST_LAP, AXIS_MID_STRIDE, AXIS_MOVE_STEPS, AXIS_POWER_USE,
    AXIS_SIDE_HUSTLE, AXIS_SK, AXIS_TURN, AXIS_TWO_PLAYER, CartesianSpace, MP_AXIS_COUNT,
    dedup_strings, format_hv_level,
};
use super::types::{
    BoardId, FeaturePlanDomains, FeaturePlanSpec, GridConfig, HazardVoidPair, SkCombo, SweepConfig,
};
use crate::row::LabRow;
use lablife_audience::{RulesetAxes, try_build_ruleset_from_axes};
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

impl<'a> GridConfigChoices<'a> {
    fn normalized(&self) -> NormalizedAxes<'a> {
        let market_mode = effective_market_mode(&self.hv.market_mode);
        NormalizedAxes {
            board: self.board.as_str(),
            turn_order: self.turn_order,
            hazards: self.hv.hazards.as_str(),
            void_rule: self.hv.void_rule.as_str(),
            hazard_move: self.hazard_move,
            luck: self.sk.luck.as_str(),
            sanctuary_slot: self.sk.slot.as_str(),
            sanctuary_mode: self.sk.mode.as_str(),
            command: self.command,
            know_how_override: self.sk.kh_ov.as_str(),
            deck_exhaustion: effective_deck_exhaustion(self.deck_exhaustion),
            move_steps: effective_move_steps(self.move_steps),
            power_use: effective_power_use(self.power_use),
            fresh_hex: effective_fresh_hex(self.fresh_hex),
            goal_swap: effective_goal_swap(&self.hv.void_rule, &self.hv.goal_swap),
            market_mode,
            chapters_mode: effective_chapters_mode(self.chapters_mode),
            side_hustle_mode: effective_side_hustle_mode(self.side_hustle_mode),
            greed_reinvention: effective_greed_reinvention(self.greed_reinvention),
            last_lap_finale: effective_last_lap_finale(self.last_lap_finale),
            mid_stride_play: effective_mid_stride_play(self.mid_stride_play),
            creativity_mode: effective_creativity_mode(market_mode, &self.hv.creativity_mode),
            faith_mode: effective_faith_mode(self.faith_mode),
            two_player_mode: effective_two_player_mode(self.two_player_mode),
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

fn format_extra_slug(n: &NormalizedAxes<'_>) -> String {
    let mut s = String::new();
    if n.deck_exhaustion == "no-reshuffle-sd" {
        s.push_str("-nosd");
    }
    if n.power_use == "optional" {
        s.push_str("-optp");
    }
    match n.fresh_hex {
        "once-per-turn" => s.push_str("-fh1"),
        "exclude-turn-start" => s.push_str("-fhx"),
        _ => {}
    }
    match n.goal_swap {
        "draw2-pick1" => s.push_str("-gd2"),
        "crossroads3" => s.push_str("-gc3"),
        _ => {}
    }
    match n.market_mode {
        "open-2" => s.push_str("-m2"),
        "open-3" => s.push_str("-m3"),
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
    if n.last_lap_finale == "on" {
        s.push_str("-ll");
    }
    if n.mid_stride_play == "on" {
        s.push_str("-ms");
    }
    if n.creativity_mode == "board-or-market" {
        s.push_str("-crm");
    }
    if n.faith_mode == "table-goal-fallback" {
        s.push_str("-fat");
    }
    match n.two_player_mode {
        "twin-explorers-min" => s.push_str("-twm"),
        "twin-explorers-sum" => s.push_str("-tws"),
        _ => {}
    }
    s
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

        let ref_hv = self.hazard_void_pairs.first();
        let ref_sk_obj = self.sk_combos.first();
        let ref_board = self.boards.first().map_or("open", |b| b.as_str());
        let ref_turn = self.turns.first().map_or("choice", String::as_str);
        let ref_hazard = ref_hv.map_or("physical-only", |p| p.hazards.as_str());
        let ref_void = ref_hv.map_or("optional-swap", |p| p.void_rule.as_str());
        let ref_gs = ref_hv.map_or("blind-top", |p| p.goal_swap.as_str());
        let ref_mkt = ref_hv.map_or("blind-deck", |p| p.market_mode.as_str());
        let ref_cr = ref_hv.map_or("board-only", |p| p.creativity_mode.as_str());
        let ref_hmove = self.hmoves.first().map_or("ricochet", String::as_str);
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
        let ref_gr = self
            .greed_reinventions
            .first()
            .map_or("off", String::as_str);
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
            let n = NormalizedAxes::from_axes(ax);
            push_extra(n.board, ref_board, &base.boards, &mut ex_boards);
            push_extra(n.turn_order, ref_turn, &base.turns, &mut ex_turns);
            push_extra(n.hazards, ref_hazard, &base.hazards, &mut ex_hazards);
            push_extra(n.void_rule, ref_void, &base.voids, &mut ex_voids);
            push_extra(n.hazard_move, ref_hmove, &base.hmoves, &mut ex_hmoves);
            push_extra(n.luck, ref_luck, &base.lucks, &mut ex_lucks);
            push_extra(&n.sk_key(), ref_sk, &base.sks, &mut ex_sks);
            if n.sanctuary_slot != ref_slot {
                ex_slots.insert(n.sanctuary_slot.to_owned());
            }
            push_extra(n.command, ref_cmd, &base.cmds, &mut ex_cmds);
            push_extra(n.deck_exhaustion, ref_deck, &base.decks, &mut ex_decks);
            push_extra(n.move_steps, ref_ms, &base.move_steps, &mut ex_ms);
            push_extra(n.power_use, ref_pu, &base.power_uses, &mut ex_pu);
            push_extra(n.fresh_hex, ref_fh, &base.fresh_hexes, &mut ex_fh);
            push_extra(n.goal_swap, ref_gs, &base.goal_swaps, &mut ex_gs);
            push_extra(n.market_mode, ref_mkt, &base.market_modes, &mut ex_mkt);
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
            push_extra(
                n.last_lap_finale,
                ref_ll,
                &base.last_lap_finales,
                &mut ex_ll,
            );
            push_extra(
                n.mid_stride_play,
                ref_mid,
                &base.mid_stride_plays,
                &mut ex_mid,
            );
            push_extra(
                n.creativity_mode,
                ref_cr,
                &base.creativity_modes,
                &mut ex_cr,
            );
            push_extra(n.faith_mode, ref_fa, &base.faith_modes, &mut ex_fa);
            push_extra(
                n.two_player_mode,
                ref_tp,
                &base.two_player_modes,
                &mut ex_tp,
            );
        }

        let any_extra = [
            &ex_boards,
            &ex_turns,
            &ex_hazards,
            &ex_voids,
            &ex_hmoves,
            &ex_lucks,
            &ex_sks,
            &ex_cmds,
            &ex_decks,
            &ex_ms,
            &ex_pu,
            &ex_fh,
            &ex_gs,
            &ex_mkt,
            &ex_ch,
            &ex_sh,
            &ex_gr,
            &ex_ll,
            &ex_mid,
            &ex_cr,
            &ex_fa,
            &ex_tp,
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
        let norm = c.normalized();
        let axes = norm.into_key_ruleset_axes();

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
        let extra_slug = format_extra_slug(&norm);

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
    pub fn decode_index(&self, board: BoardId, rem: usize) -> GridConfig {
        let mut coords = [0usize; MP_AXIS_COUNT];
        let per_board_rem = rem % self.per_board_total;
        let _ok = self
            .factor_space
            .decode_index_into(per_board_rem, &mut coords);

        self.make_config(&GridConfigChoices {
            board,
            turn_order: &self.turns[coords[AXIS_TURN]],
            hv: &self.hazard_void_pairs[coords[AXIS_HV]],
            hazard_move: &self.hmoves[coords[AXIS_HMOVE]],
            sk: &self.sk_combos[coords[AXIS_SK]],
            command: &self.cmds[coords[AXIS_CMD]],
            deck_exhaustion: &self.decks[coords[AXIS_DECK]],
            move_steps: &self.move_steps[coords[AXIS_MOVE_STEPS]],
            power_use: &self.power_uses[coords[AXIS_POWER_USE]],
            fresh_hex: &self.fresh_hexes[coords[AXIS_FRESH_HEX]],
            chapters_mode: &self.chapters_modes[coords[AXIS_CHAPTERS]],
            side_hustle_mode: &self.side_hustle_modes[coords[AXIS_SIDE_HUSTLE]],
            greed_reinvention: &self.greed_reinventions[coords[AXIS_GREED]],
            last_lap_finale: &self.last_lap_finales[coords[AXIS_LAST_LAP]],
            mid_stride_play: &self.mid_stride_plays[coords[AXIS_MID_STRIDE]],
            faith_mode: &self.faith_modes[coords[AXIS_FAITH]],
            two_player_mode: &self.two_player_modes[coords[AXIS_TWO_PLAYER]],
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
        let hv_level = format_hv_level(
            n.hazards,
            n.void_rule,
            n.goal_swap,
            n.market_mode,
            n.creativity_mode,
        );
        let sk_level = n.combo_key();
        let fs = &self.factor_space;
        let _board_idx = fs.lookup_level(AXIS_BOARD, n.board)?;
        let _turn_idx = fs.lookup_level(AXIS_TURN, n.turn_order)?;
        let hv_idx = fs.lookup_level(AXIS_HV, &hv_level)?;
        let _hm_idx = fs.lookup_level(AXIS_HMOVE, n.hazard_move)?;
        let _cmd_idx = fs.lookup_level(AXIS_CMD, n.command)?;
        let sk_idx = fs.lookup_level(AXIS_SK, &sk_level)?;
        let _deck_idx = fs.lookup_level(AXIS_DECK, n.deck_exhaustion)?;
        let _ms_idx = fs.lookup_level(AXIS_MOVE_STEPS, n.move_steps)?;
        let _pu_idx = fs.lookup_level(AXIS_POWER_USE, n.power_use)?;
        let _fh_idx = fs.lookup_level(AXIS_FRESH_HEX, n.fresh_hex)?;
        let _ch_idx = fs.lookup_level(AXIS_CHAPTERS, n.chapters_mode)?;
        let _sh_idx = fs.lookup_level(AXIS_SIDE_HUSTLE, n.side_hustle_mode)?;
        let _gr_idx = fs.lookup_level(AXIS_GREED, n.greed_reinvention)?;
        let _ll_idx = fs.lookup_level(AXIS_LAST_LAP, n.last_lap_finale)?;
        let _mid_idx = fs.lookup_level(AXIS_MID_STRIDE, n.mid_stride_play)?;
        let _fa_idx = fs.lookup_level(AXIS_FAITH, n.faith_mode)?;
        let _tp_idx = fs.lookup_level(AXIS_TWO_PLAYER, n.two_player_mode)?;
        self.try_make_config(&GridConfigChoices {
            board,
            turn_order: n.turn_order,
            hv: &self.hazard_void_pairs[hv_idx],
            hazard_move: n.hazard_move,
            sk: &self.sk_combos[sk_idx],
            command: n.command,
            deck_exhaustion: n.deck_exhaustion,
            move_steps: n.move_steps,
            power_use: n.power_use,
            fresh_hex: n.fresh_hex,
            chapters_mode: n.chapters_mode,
            side_hustle_mode: n.side_hustle_mode,
            greed_reinvention: n.greed_reinvention,
            last_lap_finale: n.last_lap_finale,
            mid_stride_play: n.mid_stride_play,
            faith_mode: n.faith_mode,
            two_player_mode: n.two_player_mode,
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
