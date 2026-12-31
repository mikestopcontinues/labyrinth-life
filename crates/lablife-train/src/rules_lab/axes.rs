use super::RulesLabAxes;
use crate::eval::SeatAgent;
use anyhow::{Result, anyhow};
use lablife_ai::fast_net::FastNet;
use lablife_ai::mcts::{MctsConfig, SearchStrategy};
use lablife_core::AxisId;
use lablife_rules::types::RulesetSpec;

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
    pub(super) ruleset: RulesetSpec,
    pub(super) targets_by_p: [i16; 7], // indexed by player count 2..=6
}

pub(super) fn schedule_targets(target_offset: i16) -> [i16; 7] {
    lablife_lab::surrogate::resolve_auto_targets(target_offset)
}

pub(crate) fn try_build_ruleset_from_axes(axes: &RulesLabAxes) -> Result<RulesetSpec, String> {
    lablife_audience::try_build_ruleset_from_axes(axes).map_err(|e| e.to_string())
}

pub(crate) fn count_rules_weight(a: &RulesLabAxes) -> u8 {
    lablife_audience::count_rules_weight(a)
}

pub(super) fn make_spec(axes: RulesLabAxes) -> Result<RulesLabSpec> {
    use std::fmt::Write as _;

    let targets_by_p = schedule_targets(axes.target_offset);
    let ruleset = try_build_ruleset_from_axes(&axes).map_err(|e| anyhow!(e))?;
    let mut id = format!(
        "{}-{}-{}-{}-{}-{}-{}",
        axes.board,
        axes.hazard_move,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.luck,
        axes.philosophy_mode,
        axes.command
    );
    let mut label = format!(
        "{} · {} · Sanc:{}/{} · Luck:{} · Phil:{} · Cmd:{}",
        axes.board,
        axes.hazard_move,
        axes.sanctuary_slot,
        axes.sanctuary_mode,
        axes.luck,
        axes.philosophy_mode,
        axes.command
    );

    for (axis, raw) in [
        (AxisId::FreshHex, axes.fresh_hex.as_str()),
        (AxisId::GoalSwap, axes.goal_swap.as_str()),
        (AxisId::Stealth, axes.stealth_mode.as_str()),
        (AxisId::Charm, axes.charm_mode.as_str()),
        (AxisId::Chapters, axes.chapters_mode.as_str()),
        (AxisId::SideHustle, axes.side_hustle_mode.as_str()),
        (AxisId::GreedReinvention, axes.greed_reinvention.as_str()),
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
        RulesLabAxes::canonical_baseline()
    }

    #[test]
    fn make_spec_distinguishes_every_active_v13_axis() {
        type AxisMutator = fn(&mut RulesLabAxes);

        let base = make_spec(baseline_open_axes()).expect("baseline spec");
        let mut seen_ids = std::collections::HashSet::from([base.id.clone()]);

        let mutations: [(&str, AxisMutator); 10] = [
            ("board", |a| a.board = "pm18".into()),
            ("hazard_move", |a| a.hazard_move = "ricochet".into()),
            ("fresh_hex", |a| a.fresh_hex = "once-per-turn".into()),
            ("goal_swap", |a| a.goal_swap = "draw1-pick-hand".into()),
            ("sanctuary_mode", |a| a.sanctuary_mode = "card-only".into()),
            ("philosophy_mode", |a| {
                a.philosophy_mode = "keep-goal-hand".into();
            }),
            ("stealth_mode", |a| a.stealth_mode = "local-teleport".into()),
            ("charm_mode", |a| a.charm_mode = "peek-and-swap".into()),
            ("chapters_mode", |a| a.chapters_mode = "midlife-50".into()),
            ("side_hustle_mode", |a| {
                a.side_hustle_mode = "luck-only".into();
            }),
        ];

        for (name, mutate) in mutations {
            let mut ax = baseline_open_axes();
            mutate(&mut ax);
            let sp = make_spec(ax).unwrap_or_else(|e| panic!("{name} spec failed: {e}"));
            assert_ne!(sp.id, base.id, "axis '{name}' must change spec.id");
            assert!(
                seen_ids.insert(sp.id.clone()),
                "axis '{name}' collided on spec id {}",
                sp.id
            );
        }
    }
}
