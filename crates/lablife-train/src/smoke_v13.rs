//! Stage-0 zero-GPU `v13` per-option smoke test covering all **14 active axes × every option**.

use anyhow::{Result, anyhow, bail};
use lablife_ai::encoder::{encode_actions, encode_state, get_candidate_actions};
use lablife_ai::heuristic::{AiDifficulty, choose_ai_action};
use lablife_core::hash_seed;
use lablife_rules::engine::{
    apply_action_mut, create_game, get_acting_player_index, validate_invariants,
};
use lablife_rules::types::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GameAction,
    GamePhase, GoalSwapMode, HazardMoveMode, LuckMode, PhilosophyMode, Power, RulesetSpec,
    SanctuaryScope, SideHustleMode, StealthMode,
};
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct V13SmokeReport {
    pub cases_run: usize,
    pub games_run: usize,
    pub completed_games: usize,
    pub avg_turns: f64,
    pub card_sanctuary_uses: u64,
    pub charm_peeks: u64,
    pub charm_swaps: u64,
    pub pick_goal_from_hand_actions: u64,
    pub local_teleport_stealth_uses: u64,
    pub philosophy_uses: u64,
    pub chapter_pivots: u64,
    pub side_hustle_triggers: u64,
    pub greed_reinventions: u64,
}

fn build_all_option_cases() -> Vec<(String, usize, i16, RulesetSpec)> {
    let base = RulesetSpec::canonical();
    let mut cases = Vec::new();
    let mut push = |name: String, players: usize, target: i16, rs: RulesetSpec| {
        cases.push((name, players, target, rs));
    };

    // 1. All 4 DefenseSlot x 5 SanctuaryScope combinations (16 states)
    push(
        "slot-none".to_owned(),
        3,
        14,
        RulesetSpec {
            defense: DefenseSlot::None {
                luck: LuckMode::Draw3Keep3,
                philosophy: PhilosophyMode::DiscardBlindTop,
            },
            ..base
        },
    );
    for scope in [
        SanctuaryScope::SelfOrPerimeter,
        SanctuaryScope::SelfAndPerimeter,
        SanctuaryScope::CardOnly,
        SanctuaryScope::SelfOrCard,
        SanctuaryScope::SelfAndCard,
    ] {
        push(
            format!("slot-know-how-{}", scope.as_axis_str()),
            3,
            14,
            RulesetSpec {
                defense: DefenseSlot::KnowHow {
                    sanctuary: scope,
                    luck: LuckMode::Draw3Keep3,
                    philosophy: PhilosophyMode::DiscardBlindTop,
                },
                ..base
            },
        );
        push(
            format!("slot-luck-{}", scope.as_axis_str()),
            3,
            14,
            RulesetSpec {
                defense: DefenseSlot::Luck {
                    sanctuary: scope,
                    philosophy: PhilosophyMode::DiscardDraw2Pick1,
                },
                ..base
            },
        );
        push(
            format!("slot-phil-{}", scope.as_axis_str()),
            3,
            14,
            RulesetSpec {
                defense: DefenseSlot::Philosophy {
                    sanctuary: scope,
                    luck: LuckMode::Draw2Keep3,
                },
                ..base
            },
        );
    }

    // 2. Both BoardTopology & HazardMoveMode & FreshHexMode & GreedReinvention
    for board in [BoardTopology::Open, BoardTopology::Playmat18] {
        push(
            format!("board-{}", board.as_axis_str()),
            3,
            14,
            RulesetSpec { board, ..base },
        );
    }
    for hm in [HazardMoveMode::Stop, HazardMoveMode::Ricochet] {
        push(
            format!("hmove-{}", hm.as_axis_str()),
            3,
            14,
            RulesetSpec {
                hazard_move: hm,
                ..base
            },
        );
    }
    for fh in [FreshHexMode::Off, FreshHexMode::OncePerTurn] {
        push(
            format!("fresh-hex-{}", fh.as_axis_str()),
            3,
            14,
            RulesetSpec {
                fresh_hex: fh,
                ..base
            },
        );
    }
    for gr in [false, true] {
        push(
            format!("greed-reinv-{gr}"),
            3,
            14,
            RulesetSpec {
                greed_reinvention: gr,
                ..base
            },
        );
    }

    // 3. All 3 GoalSwapMode, 3 LuckMode, 4 PhilosophyMode, 3 CommandMode
    for gs in [
        GoalSwapMode::BlindTop,
        GoalSwapMode::Draw2Pick1,
        GoalSwapMode::Draw1PickHand,
    ] {
        push(
            format!("goal-swap-{}", gs.as_axis_str()),
            3,
            14,
            RulesetSpec {
                goal_swap: gs,
                ..base
            },
        );
    }
    for luck in [
        LuckMode::Draw3Keep3,
        LuckMode::Draw2Keep3,
        LuckMode::ReplaceHand,
    ] {
        push(
            format!("luck-{}", luck.as_axis_str()),
            3,
            14,
            RulesetSpec {
                defense: DefenseSlot::None {
                    luck,
                    philosophy: PhilosophyMode::DiscardBlindTop,
                },
                ..base
            },
        );
    }
    for philosophy in [
        PhilosophyMode::DiscardBlindTop,
        PhilosophyMode::DiscardDraw2Pick1,
        PhilosophyMode::DiscardDraw1Hand,
        PhilosophyMode::KeepGoalHand,
    ] {
        push(
            format!("phil-{}", philosophy.as_axis_str()),
            3,
            14,
            RulesetSpec {
                defense: DefenseSlot::None {
                    luck: LuckMode::Draw3Keep3,
                    philosophy,
                },
                ..base
            },
        );
    }
    for command in [
        CommandMode::Canon5,
        CommandMode::Canon3,
        CommandMode::Hijack3,
    ] {
        push(
            format!("cmd-{}", command.as_axis_str()),
            3,
            14,
            RulesetSpec { command, ..base },
        );
    }

    // 4. All 4 StealthMode, 3 CharmMode, 4 ChaptersMode, 4 SideHustleMode
    for stealth in [
        StealthMode::WhiteOnly,
        StealthMode::WhiteOrSameCard,
        StealthMode::SameCardOnly,
        StealthMode::LocalTeleport,
    ] {
        push(
            format!("stealth-{}", stealth.as_axis_str()),
            3,
            14,
            RulesetSpec { stealth, ..base },
        );
    }
    for charm in [
        CharmMode::FlipOnly,
        CharmMode::PeekAndSwap,
        CharmMode::FlipAndPeek,
    ] {
        push(
            format!("charm-{}", charm.as_axis_str()),
            3,
            14,
            RulesetSpec { charm, ..base },
        );
    }
    for chapters in [
        ChaptersMode::Off,
        ChaptersMode::Midlife50,
        ChaptersMode::LateTwist66,
        ChaptersMode::ThreeAct3366,
    ] {
        push(
            format!("chapters-{}", chapters.as_axis_str()),
            3,
            14,
            RulesetSpec { chapters, ..base },
        );
    }
    for side_hustle in [
        SideHustleMode::Off,
        SideHustleMode::LuckOnly,
        SideHustleMode::KnowHowOnly,
        SideHustleMode::GreedOnly,
    ] {
        push(
            format!("side-hustle-{}", side_hustle.as_axis_str()),
            3,
            14,
            RulesetSpec {
                side_hustle,
                ..base
            },
        );
    }

    cases
}

/// Runs Stage-0 zero-GPU heuristic self-play across all **14 `v13` axes × every active option**,
/// validating invariants, finite encoder features, game completion, and `> 0` activations for
/// every new `v13` mechanic (`CardSanctuary`, `CharmPeekSwap`, `PickGoalFromHand`, `LocalTeleport`,
/// `Philosophy`).
pub fn run_v13_smoke(games_per_case: usize) -> Result<V13SmokeReport> {
    let games_n = games_per_case.max(1);
    let cases = build_all_option_cases();
    let mut report = V13SmokeReport {
        cases_run: cases.len(),
        ..V13SmokeReport::default()
    };
    let mut total_turns = 0u64;

    for (name, players, target, rs) in &cases {
        for g in 0..games_n {
            let seed = format!("smoke-v13-{name}-g{g}");
            let mut state = create_game(&seed, *players, *target, *rs, None)
                .map_err(|e| anyhow!("create smoke game `{seed}`: {e}"))?;
            let mut rng = hash_seed(&format!("play:{seed}"));
            let mut enc_checked = 0usize;
            for step in 0..1800usize {
                if matches!(state.phase, GamePhase::GameOver { .. }) {
                    break;
                }
                let _ = get_acting_player_index(&state)
                    .ok_or_else(|| anyhow!("missing actor in smoke game `{seed}` step {step}"))?;
                let cands = get_candidate_actions(&state, &mut rng);
                if enc_checked < 4 && !cands.is_empty() {
                    let sf = encode_state(&state);
                    let af = encode_actions(&state, &cands);
                    if !sf.iter().all(|v| v.is_finite())
                        || !af.iter().flat_map(|r| r.iter()).all(|v| v.is_finite())
                    {
                        bail!("non-finite encoded feature in `{seed}` step {step}");
                    }
                    enc_checked += 1;
                }
                let diff = if (step + g).is_multiple_of(2) {
                    AiDifficulty::Hard
                } else {
                    AiDifficulty::Medium
                };
                let act = choose_ai_action(&state, diff, &mut rng);
                if matches!(act, GameAction::PickGoalFromHand { .. }) {
                    report.pick_goal_from_hand_actions += 1;
                }
                if rs.stealth == StealthMode::LocalTeleport
                    && matches!(act, GameAction::PowerStealth { .. })
                {
                    report.local_teleport_stealth_uses += 1;
                }
                apply_action_mut(&mut state, act)
                    .map_err(|e| anyhow!("illegal action in `{seed}` step {step}: {e}"))?;
                if step.is_multiple_of(40) {
                    let violations = validate_invariants(&state);
                    if !violations.is_empty() {
                        bail!("invariant violation in `{seed}` step {step}: {violations:?}");
                    }
                }
            }
            let end_violations = validate_invariants(&state);
            if !end_violations.is_empty() {
                bail!("terminal invariant violation in `{seed}`: {end_violations:?}");
            }
            report.games_run += 1;
            if matches!(state.phase, GamePhase::GameOver { .. }) {
                report.completed_games += 1;
                total_turns += u64::from(state.turn);
            }
            report.card_sanctuary_uses += u64::from(state.telemetry.sanctuary_card_uses);
            report.charm_peeks += u64::from(state.telemetry.charm_peeks);
            report.charm_swaps += u64::from(state.telemetry.charm_swaps);
            report.philosophy_uses +=
                u64::from(state.telemetry.power_usage[Power::Philosophy.index()]);
            report.chapter_pivots += u64::from(state.telemetry.chapter_pivots);
            report.side_hustle_triggers += u64::from(state.telemetry.side_hustle_triggers);
            report.greed_reinventions += u64::from(state.telemetry.greed_reinventions);
        }
    }

    report.avg_turns = (total_turns as f64) / (report.completed_games.max(1) as f64);
    if !report.avg_turns.is_finite() || report.avg_turns < 5.0 || report.avg_turns > 200.0 {
        bail!("smoke avg_turns out of bounds: {}", report.avg_turns);
    }
    if report.completed_games == 0 {
        bail!("smoke completed 0 games");
    }
    if report.card_sanctuary_uses == 0 {
        bail!("CardSanctuary saw 0 activations in Stage-0 smoke");
    }
    if report.charm_swaps == 0 || report.charm_peeks == 0 {
        bail!(
            "Charm peek/swap saw 0 activations (peeks={}, swaps={})",
            report.charm_peeks,
            report.charm_swaps
        );
    }
    if report.pick_goal_from_hand_actions == 0 {
        bail!("PickGoalFromHand saw 0 activations in Stage-0 smoke");
    }
    if report.local_teleport_stealth_uses == 0 {
        bail!("LocalTeleport saw 0 activations in Stage-0 smoke");
    }
    if report.philosophy_uses == 0 {
        bail!("Philosophy saw 0 activations in Stage-0 smoke");
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::run_v13_smoke;

    #[test]
    fn stage0_v13_all_14_axes_and_new_mechanics_smoke() {
        let rep = run_v13_smoke(2).expect("stage-0 v13 smoke");
        assert_eq!(rep.cases_run, 52);
        assert_eq!(rep.games_run, 104);
        assert!(
            rep.completed_games >= 95,
            "completed={}",
            rep.completed_games
        );
        assert!(rep.card_sanctuary_uses > 0);
        assert!(rep.charm_peeks > 0 && rep.charm_swaps > 0);
        assert!(rep.pick_goal_from_hand_actions > 0);
        assert!(rep.local_teleport_stealth_uses > 0);
        assert!(rep.philosophy_uses > 0);
    }
}
