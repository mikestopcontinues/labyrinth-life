use super::V7Axes;
use crate::eval::SeatAgent;
use crate::model::FastNet;
use lablife_ai::mcts::MctsConfig;
use lablife_rules::types::{RulesetConfig, TurnOrderMode};

pub(crate) fn az_mcts_cfg(sims: usize, dets: usize, temp: f32) -> MctsConfig {
    MctsConfig {
        simulations: sims,
        determinizations: dets,
        c_puct: 1.4,
        fpu_reduction: 0.24,
        dirichlet_alpha: 0.35,
        dirichlet_eps: 0.0,
        temperature: temp,
        use_gumbel: sims >= 4,
        gumbel_top_k: if sims <= 40 { 8 } else { 16 },
        gumbel_noise: false,
        prune_policy_target: false,
        record_features: false,
        fast_argmax_clinch: false,
    }
}

pub(crate) fn az_mcts_cfg_skill_clinch(sims: usize, dets: usize, temp: f32) -> MctsConfig {
    let mut cfg = az_mcts_cfg(sims, dets, temp);
    cfg.fast_argmax_clinch = sims >= 4 && temp <= 0.05;
    cfg
}

pub(super) fn az_det(net: &FastNet, sims: usize, dets: usize, temp: f32) -> SeatAgent<'_> {
    SeatAgent::AlphaZero {
        net,
        cfg: az_mcts_cfg(sims, dets, temp),
    }
}

pub(super) struct V7Spec {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) axes: V7Axes,
    pub(super) ruleset: RulesetConfig,
    pub(super) targets_by_p: [i16; 7], // indexed by player count 2..=6
}

pub(super) fn schedule_targets(to: &str, hz: &str, target_offset: i16) -> [i16; 7] {
    let turn_order = match to {
        "move-first" => TurnOrderMode::MoveThenPlay,
        "play-then-move" => TurnOrderMode::PlayThenMove,
        _ => TurnOrderMode::ChoicePerTurn,
    };
    let (mp, de, vp) = match hz {
        "physical-only" => (0, -1, -1),
        "mismatch-only" => (-1, 0, 0),
        "all-three" => (-1, -1, -1),
        _ => (-1, -1, 0),
    };
    let max_t = if target_offset > 0 { 20 } else { 18 };
    let mut out = [0i16; 7];
    for (p, slot) in out.iter_mut().enumerate().skip(2) {
        let vel_adj: i16 = match (to, p) {
            ("move-first", 6) => 1,
            ("move-first", 5) => -1,
            ("move-first", _) => -2,
            ("choice", 6) => 3,
            ("choice", _) => 2,
            _ => 0,
        };
        let base_t = (crate::selfplay::v7_target_points(p, turn_order, mp, de, vp) + vel_adj)
            .clamp(7, 18);
        *slot = (base_t + target_offset).clamp(7, max_t);
    }
    out
}

pub(crate) fn try_build_ruleset_from_axes(axes: &V7Axes) -> Result<RulesetConfig, String> {
    lablife_audience::try_build_ruleset_from_axes(axes).map_err(|e| e.to_string())
}

pub(crate) fn build_ruleset_from_axes(axes: &V7Axes) -> RulesetConfig {
    try_build_ruleset_from_axes(axes).unwrap_or_else(|e| panic!("{e}"))
}

pub(crate) fn count_rules_weight(a: &V7Axes) -> u8 {
    lablife_audience::count_rules_weight(a)
}

pub(super) fn make_spec(axes: V7Axes) -> V7Spec {
    let targets_by_p = schedule_targets(&axes.turn_order, &axes.hazards, axes.target_offset);
    let ruleset = build_ruleset_from_axes(&axes);
    let mut id = format!(
        "{}-{}-{}-{}-{}-{}-{}-{}-{}",
        axes.board,
        axes.turn_order,
        axes.hazards,
        axes.void_rule,
        axes.hazard_move,
        axes.luck,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.command
    );
    {
        use std::fmt::Write as _;
        if !axes.know_how_override.is_empty() {
            let _ = write!(id, "-kh{}", axes.know_how_override);
        }
        if !axes.deck_exhaustion.is_empty() {
            let _ = write!(id, "-{}", axes.deck_exhaustion);
        }
        if axes.target_offset != 0 {
            let _ = write!(id, "-t{:+}", axes.target_offset);
        }
    }
    let mut label = format!(
        "{} · {} · {} · {} · {} · Luck:{} · Sanc:{}/{} · Cmd:{}",
        axes.board,
        axes.turn_order,
        axes.hazards,
        axes.void_rule,
        axes.hazard_move,
        axes.luck,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.command
    );
    {
        use std::fmt::Write as _;
        if !axes.know_how_override.is_empty() {
            let _ = write!(label, " · KH:{}", axes.know_how_override);
        }
        if !axes.deck_exhaustion.is_empty() {
            let _ = write!(label, " · Deck:{}", axes.deck_exhaustion);
        }
        if axes.target_offset != 0 {
            let _ = write!(label, " · T{:+}", axes.target_offset);
        }
    }
    V7Spec {
        id,
        label,
        axes,
        ruleset,
        targets_by_p,
    }
}
