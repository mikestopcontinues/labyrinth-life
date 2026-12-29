use super::RulesLabAxes;
use crate::eval::SeatAgent;
use anyhow::{Result, anyhow};
use lablife_ai::fast_net::FastNet;
use lablife_ai::mcts::{MctsConfig, SearchStrategy};
use lablife_rules::types::{RulesetConfig, TurnOrderMode};

fn az_mcts_cfg_inner(sims: usize, dets: usize, temp: f32, fast_argmax_clinch: bool) -> MctsConfig {
    let strategy = if sims == 0 {
        SearchStrategy::Direct { temperature: temp }
    } else if sims < 4 {
        SearchStrategy::Puct {
            simulations: sims,
            determinizations: dets,
            c_puct: 1.4,
            fpu_reduction: 0.24,
            dirichlet_alpha: 0.35,
            dirichlet_eps: 0.0,
            temperature: temp,
            prune_policy_target: false,
        }
    } else {
        SearchStrategy::Gumbel {
            simulations: sims,
            determinizations: dets,
            top_k: if sims <= 40 { 8 } else { 16 },
            c_puct: 1.4,
            fpu_reduction: 0.24,
            temperature: temp,
            gumbel_noise: false,
            fast_argmax_clinch,
        }
    };
    MctsConfig::from_strategy(strategy, false)
}

pub(crate) fn az_mcts_cfg(sims: usize, dets: usize, temp: f32) -> MctsConfig {
    az_mcts_cfg_inner(sims, dets, temp, false)
}

pub(crate) fn az_mcts_cfg_skill_clinch(sims: usize, dets: usize, temp: f32) -> MctsConfig {
    az_mcts_cfg_inner(sims, dets, temp, sims >= 4 && temp <= 0.05)
}

pub(super) fn az_det(net: &FastNet, sims: usize, dets: usize, temp: f32) -> SeatAgent<'_> {
    SeatAgent::AlphaZero {
        net,
        cfg: az_mcts_cfg(sims, dets, temp),
    }
}

pub(super) struct RulesLabSpec {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) axes: RulesLabAxes,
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
        let base_t = (lablife_lab::surrogate::baseline_target_points(p, turn_order, mp, de, vp)
            + vel_adj)
            .clamp(7, 18);
        *slot = (base_t + target_offset).clamp(7, max_t);
    }
    out
}

pub(crate) fn try_build_ruleset_from_axes(axes: &RulesLabAxes) -> Result<RulesetConfig, String> {
    lablife_audience::try_build_ruleset_from_axes(axes).map_err(|e| e.to_string())
}

pub(crate) fn count_rules_weight(a: &RulesLabAxes) -> u8 {
    lablife_audience::count_rules_weight(a)
}

pub(super) fn make_spec(axes: RulesLabAxes) -> Result<RulesLabSpec> {
    use lablife_core::AxisId;
    use std::fmt::Write as _;

    let targets_by_p = schedule_targets(&axes.turn_order, &axes.hazards, axes.target_offset);
    let ruleset = try_build_ruleset_from_axes(&axes).map_err(|e| anyhow!(e))?;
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

    if !axes.know_how_override.is_empty() {
        let _ = write!(id, "-kh{}", axes.know_how_override);
        let _ = write!(label, " · KH:{}", axes.know_how_override);
    }
    if !axes.deck_exhaustion.is_empty() {
        let _ = write!(id, "-{}", axes.deck_exhaustion);
        let _ = write!(label, " · Deck:{}", axes.deck_exhaustion);
    }
    for (axis, raw) in [
        (AxisId::PowerUse, axes.power_use.as_str()),
        (AxisId::FreshHex, axes.fresh_hex.as_str()),
        (AxisId::GoalSwap, axes.goal_swap.as_str()),
        (AxisId::Chapters, axes.chapters_mode.as_str()),
        (AxisId::SideHustle, axes.side_hustle_mode.as_str()),
        (AxisId::GreedReinvention, axes.greed_reinvention.as_str()),
        (AxisId::LastLap, axes.last_lap_finale.as_str()),
        (AxisId::MidStride, axes.mid_stride_play.as_str()),
        (AxisId::Market, axes.market_mode.as_str()),
        (AxisId::Creativity, axes.creativity_mode.as_str()),
        (AxisId::Faith, axes.faith_mode.as_str()),
        (AxisId::TwoPlayerMode, axes.two_player_mode.as_str()),
    ] {
        let norm = axis.normalize_option(raw).unwrap_or(raw);
        if !norm.is_empty() && norm != axis.rules_default() {
            let _ = write!(id, "-{}={norm}", axis.short_key());
            let _ = write!(label, " · {}:{norm}", axis.short_key());
        }
    }
    if axes.target_offset != 0 {
        let _ = write!(id, "-t{:+}", axes.target_offset);
        let _ = write!(label, " · T{:+}", axes.target_offset);
    }
    Ok(RulesLabSpec {
        id,
        label,
        axes,
        ruleset,
        targets_by_p,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline_open_axes() -> RulesLabAxes {
        RulesLabAxes {
            board: "open".into(),
            turn_order: "choice".into(),
            hazards: "physical-only".into(),
            void_rule: "optional-swap".into(),
            hazard_move: "stop".into(),
            luck: "draw2-keep3".into(),
            sanctuary_slot: "know-how".into(),
            sanctuary_mode: "self-or-perim".into(),
            command: "hijack3".into(),
            ..Default::default()
        }
    }

    #[test]
    fn make_spec_distinguishes_every_active_upper_axis() {
        type AxisMutator = fn(&mut RulesLabAxes);

        let base = make_spec(baseline_open_axes()).expect("baseline spec");
        let mut seen_ids = std::collections::HashSet::from([base.id.clone()]);

        let mutations: [(&str, AxisMutator); 12] = [
            ("power_use", |a| a.power_use = "optional".into()),
            ("fresh_hex", |a| a.fresh_hex = "once-per-turn".into()),
            ("goal_swap", |a| a.goal_swap = "draw2-pick1".into()),
            ("market_mode", |a| a.market_mode = "open-3".into()),
            ("chapters_mode", |a| a.chapters_mode = "midlife-50".into()),
            ("side_hustle_mode", |a| {
                a.side_hustle_mode = "luck-only".into();
            }),
            ("greed_reinvention", |a| a.greed_reinvention = "on".into()),
            ("last_lap_finale", |a| a.last_lap_finale = "on".into()),
            ("mid_stride_play", |a| a.mid_stride_play = "on".into()),
            ("creativity_mode", |a| {
                a.market_mode = "open-2".into();
                a.creativity_mode = "board-or-market".into();
            }),
            ("faith_mode", |a| {
                a.faith_mode = "table-goal-fallback".into();
            }),
            ("two_player_mode", |a| {
                a.two_player_mode = "twin-explorers-sum".into();
            }),
        ];

        for (name, mutate) in mutations {
            let mut ax = baseline_open_axes();
            mutate(&mut ax);
            let sp = make_spec(ax).unwrap_or_else(|e| panic!("{name} spec failed: {e}"));
            assert_ne!(
                sp.id, base.id,
                "upper axis '{name}' must produce a distinct spec.id"
            );
            assert_ne!(
                sp.label, base.label,
                "upper axis '{name}' must produce a distinct spec.label"
            );
            assert!(
                seen_ids.insert(sp.id.clone()),
                "upper axis '{name}' collided with another spec id: {}",
                sp.id
            );
        }

        // Alias normalization produces identical IDs (`open2` == `open-2`), and explicit
        // baseline defaults match omitted empty strings (`blind-deck` == `""`).
        let mut ax_alias = baseline_open_axes();
        ax_alias.market_mode = "open2".into();
        let mut ax_canon = baseline_open_axes();
        ax_canon.market_mode = "open-2".into();
        assert_eq!(
            make_spec(ax_alias).expect("alias").id,
            make_spec(ax_canon).expect("canon").id
        );

        let mut ax_explicit_default = baseline_open_axes();
        ax_explicit_default.market_mode = "blind-deck".into();
        ax_explicit_default.two_player_mode = "standard".into();
        assert_eq!(
            make_spec(ax_explicit_default).expect("explicit default").id,
            base.id
        );
    }
}
