use super::axes::az_det;
use crate::eval::{SeatAgent, run_arena_match};
use anyhow::Result;
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::AiDifficulty;
use lablife_rules::types::{
    BoardTopology, ChaptersMode, CharmMode, CommandMode, DefenseSlot, FreshHexMode, GoalSwapMode,
    HazardMoveMode, LuckMode, PhilosophyMode, RulesetSpec, SanctuaryScope, SideHustleMode,
    StealthMode,
};

/// Per-axis `v13` Evaluator Calibration Audit: verifies `AlphaZero` (`Club 48 sims Gumbel-16, T=0`)
/// beats `Heuristic(Hard)` by >= 65% across all active `v13` slices.
pub fn run_rules_lab_calibration(net: &FastNet, games: usize) -> Result<()> {
    let az48 = az_det(net, 48, 1, 0.0);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);
    let base = RulesetSpec::canonical();

    let slices: Vec<(&str, i16, RulesetSpec)> = vec![
        ("1. Canonical v13 Open (T=19)", 19, base),
        (
            "2. Open · Ricochet · FreshHex · Void Hand",
            19,
            RulesetSpec {
                hazard_move: HazardMoveMode::Ricochet,
                fresh_hex: FreshHexMode::OncePerTurn,
                goal_swap: GoalSwapMode::Draw1PickHand,
                ..base
            },
        ),
        (
            "3. Sanc(CardOnly)→KnowHow · Cmd Canon3",
            19,
            RulesetSpec {
                defense: DefenseSlot::KnowHow {
                    sanctuary: SanctuaryScope::CardOnly,
                    luck: LuckMode::Draw3Keep3,
                    philosophy: PhilosophyMode::DiscardBlindTop,
                },
                command: CommandMode::Canon3,
                ..base
            },
        ),
        (
            "4. Sanc(SelfOrCard)→Luck · SideHustle Luck",
            19,
            RulesetSpec {
                defense: DefenseSlot::Luck {
                    sanctuary: SanctuaryScope::SelfOrCard,
                    philosophy: PhilosophyMode::DiscardDraw2Pick1,
                },
                side_hustle: SideHustleMode::LuckOnly,
                ..base
            },
        ),
        (
            "5. Sanc(SelfAndCard)→Philosophy · Ch50",
            19,
            RulesetSpec {
                defense: DefenseSlot::Philosophy {
                    sanctuary: SanctuaryScope::SelfAndCard,
                    luck: LuckMode::Draw2Keep3,
                },
                chapters: ChaptersMode::Midlife50,
                ..base
            },
        ),
        (
            "6. Phil KeepGoalHand · No Sanctuary · ReplaceHand",
            19,
            RulesetSpec {
                defense: DefenseSlot::None {
                    luck: LuckMode::ReplaceHand,
                    philosophy: PhilosophyMode::KeepGoalHand,
                },
                ..base
            },
        ),
        (
            "7. Charm PeekAndSwap · Stealth SameCardOnly",
            19,
            RulesetSpec {
                charm: CharmMode::PeekAndSwap,
                stealth: StealthMode::SameCardOnly,
                ..base
            },
        ),
        (
            "8. Charm FlipAndPeek · Stealth LocalTeleport",
            19,
            RulesetSpec {
                charm: CharmMode::FlipAndPeek,
                stealth: StealthMode::LocalTeleport,
                ..base
            },
        ),
        (
            "9. Playmat18 · Ricochet · Command Canon5",
            19,
            RulesetSpec {
                board: BoardTopology::Playmat18,
                hazard_move: HazardMoveMode::Ricochet,
                command: CommandMode::Canon5,
                ..base
            },
        ),
        (
            "10. Playmat18 · Full v13 Mechanics Stack",
            19,
            RulesetSpec {
                board: BoardTopology::Playmat18,
                goal_swap: GoalSwapMode::Draw1PickHand,
                defense: DefenseSlot::KnowHow {
                    sanctuary: SanctuaryScope::SelfOrCard,
                    luck: LuckMode::Draw2Keep3,
                    philosophy: PhilosophyMode::DiscardDraw1Hand,
                },
                stealth: StealthMode::LocalTeleport,
                charm: CharmMode::PeekAndSwap,
                chapters: ChaptersMode::ThreeAct3366,
                side_hustle: SideHustleMode::GreedOnly,
                ..base
            },
        ),
    ];

    println!(
        "=== v13 AlphaZero Per-Slice Evaluator Calibration Audit (AZ-48 Gumbel-16 T=0 vs Hard, {games}g/slice) ==="
    );
    let mut pass_cnt = 0usize;
    for (name, tgt, rs) in &slices {
        let r_vs_h = run_arena_match("cal-h", &[az48, hard], *tgt, rs, None, games)?;
        let r_sym = run_arena_match("cal-s", &[az48, az48], *tgt, rs, None, games)?;
        let wr = r_vs_h.win_rates[0] * 100.0;
        let ok = wr >= 65.0;
        if ok {
            pass_cnt += 1;
        }
        println!(
            "  {:<52} | vs Hard {:>5.1}% [{}] | Brier {:.3} | KL {:.3} | Q-Spr {:.3} | {:.1}t",
            name,
            wr,
            if ok { "PASS" } else { "WARN" },
            r_sym.midgame_value_brier,
            r_sym.avg_kl_policy_prior,
            r_sym.avg_q_spread,
            r_sym.avg_turns
        );
    }
    println!(
        "Calibration Gate: {pass_cnt}/{} slices >= 65% vs debiased Hard",
        slices.len()
    );
    Ok(())
}
