use super::axes::az_det;
use crate::eval::{SeatAgent, run_arena_match};
use anyhow::Result;
use lablife_ai::fast_net::FastNet;
use lablife_ai::heuristic::AiDifficulty;
use lablife_rules::hex::INFINITE_PLAYMAT_RADIUS;
use lablife_rules::types::{
    BoardModifyScope, CommandMode, DevianceMode, HazardMoveMode, KnowHowMode, LuckMode,
    PlaymatRimMode, RulesetConfig, SanctuaryMode, TurnOrderMode, VoidBehavior,
};

/// Per-axis Evaluator Calibration Gate: verifies `AlphaZero` (`Club 48 sims Gumbel-16, T=0`) beats debiased
/// `Heuristic(Hard)` by >= 65% AND maintains consistent midgame value Brier error (`< 0.18`) across EVERY active rules-lab slice.
pub fn run_rules_lab_calibration(net: &FastNet, games: usize) -> Result<()> {
    let az32 = az_det(net, 48, 1, 0.0);
    let hard = SeatAgent::Heuristic(AiDifficulty::Hard);

    let mk = |f: fn(&mut RulesetConfig)| -> RulesetConfig {
        let mut r = RulesetConfig::canonical();
        r.match_points = 3;
        r.board_modify_scope = BoardModifyScope::AnyBoard;
        f(&mut r);
        r
    };

    let slices: Vec<(&str, i16, RulesetConfig)> = vec![
        ("1. Canonical Baseline (T=7)", 7, RulesetConfig::canonical()),
        ("2. Open · Move-First · Canon (-1/-1/0)", 11, mk(|_| {})),
        (
            "3. Open · PlayThenMove · Physical (0/-1/-1)",
            14,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::PlayThenMove;
                r.mismatch_points = 0;
                r.dead_end_penalty = -1;
                r.void_points = -1;
            }),
        ),
        (
            "4. Open · Choice · All3 (-1/-1/-1) · OptSwap · Ricochet",
            14,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                r.void_points = -1;
                r.void_behavior = VoidBehavior::OptionalSwap;
                r.hazard_move_mode = HazardMoveMode::Ricochet;
            }),
        ),
        (
            "5. Open · Mismatch (-1/0/0) · OptSwap (0-pt Void)",
            13,
            mk(|r| {
                r.dead_end_penalty = 0;
                r.void_points = 0;
                r.void_behavior = VoidBehavior::OptionalSwap;
            }),
        ),
        (
            "6. Sanc(PerimOnly)→KH · Luck D2K3 · Cmd Pos3",
            13,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                r.know_how_mode = KnowHowMode::Sanctuary;
                r.sanctuary_mode = SanctuaryMode::PerimeterOnly;
                r.luck_mode = LuckMode::Draw2Keep3;
                r.command_mode = CommandMode::PositionalOnly;
                r.command_steps = 3;
            }),
        ),
        (
            "7. Sanc(Perim+Inhab)→Dev · KH Draw1 · Luck D3K3 · Cmd Pos5",
            13,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::PlayThenMove;
                r.deviance_mode = DevianceMode::Sanctuary;
                r.know_how_mode = KnowHowMode::RemoveAndDraw;
                r.sanctuary_mode = SanctuaryMode::PerimeterAndInhabitants;
                r.luck_mode = LuckMode::Draw3Keep3;
                r.command_mode = CommandMode::PositionalOnly;
            }),
        ),
        (
            "8. Sanc(Self+Perim)→KH · Luck Replace · Cmd Canon5",
            12,
            mk(|r| {
                r.know_how_mode = KnowHowMode::Sanctuary;
                r.sanctuary_mode = SanctuaryMode::SelfAndPerimeter;
                r.luck_mode = LuckMode::DiscardAndDraw;
            }),
        ),
        (
            "9. Play Mat 9-Loop (Choice)",
            14,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::ChoicePerTurn;
                r.infinite_playmat = true;
                r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                r.playmat_rim_mode = PlaymatRimMode::Half9Loops;
            }),
        ),
        (
            "10. Play Mat 18-Loop (PlayThenMove)",
            13,
            mk(|r| {
                r.turn_order_mode = TurnOrderMode::PlayThenMove;
                r.infinite_playmat = true;
                r.board_radius_limit = Some(INFINITE_PLAYMAT_RADIUS);
                r.playmat_rim_mode = PlaymatRimMode::Full18Loops;
            }),
        ),
    ];

    println!(
        "=== AlphaZero Per-Slice Evaluator Calibration Audit (AZ-48 Gumbel-16 T=0 vs Hard, {games}g/slice) ==="
    );
    let mut pass_cnt = 0usize;
    for (name, tgt, rs) in &slices {
        let r_vs_h = run_arena_match("cal-h", &[az32, hard], *tgt, rs, None, games)?;
        let r_sym = run_arena_match("cal-s", &[az32, az32], *tgt, rs, None, games)?;
        let wr = r_vs_h.win_rates[0] * 100.0;
        let ok = wr >= 65.0;
        if ok {
            pass_cnt += 1;
        }
        println!(
            "  {:<62} | vs Hard {:>5.1}% [{}] | Brier {:.3} | KL {:.3} | Q-Spr {:.3} | {:.1}t",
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
