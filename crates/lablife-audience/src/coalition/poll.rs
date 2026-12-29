use super::{BggPlayerCountPollRow, PlayerCountTelemetrySlice, round4};
use lablife_core::{CommandMode, RulesetConfig, TurnOrderMode, TwoPlayerMode};

/// Projects the BGG community 2P–5P player-count poll (`best` / `recommended` / `not_recommended`)
/// from per-player-count game duration, turn wait time, skill lift, and sudden-death telemetry.
pub fn predict_bgg_player_count_poll(
    ruleset: &RulesetConfig,
    slices: &[PlayerCountTelemetrySlice],
) -> Vec<BggPlayerCountPollRow> {
    let is_choice_turn = ruleset.turn_order_mode == TurnOrderMode::ChoicePerTurn;
    let base_sec_per_turn = if is_choice_turn { 31.0 } else { 26.0 }
        + if ruleset.infinite_playmat { -1.5 } else { 0.0 };

    (2usize..=5usize)
        .map(|p_count| {
            let found = slices.iter().find(|s| s.player_count == p_count);
            let avg_turns = found.map_or(24.0 + (p_count as f64) * 2.5, |s| s.avg_turns);
            let sd_rate = found.map_or(0.02, |s| s.sudden_death_rate);
            let dl_rate = found.map_or(0.0, |s| s.deadlock_or_timeout_rate);
            let skill_wr = found.and_then(|s| s.skill_win_rate);

            let sec_per_turn = base_sec_per_turn + ((p_count.saturating_sub(3)) as f64) * 1.8;
            let estimated_minutes = ((avg_turns * sec_per_turn * 1.25) / 60.0)
                .clamp(10.0, 120.0)
                .round() as i32;
            let mean_wait_sec = (((p_count - 1) as f64) * sec_per_turn).round() as i32;

            let baseline_chance = 1.0 / (p_count as f64);
            let skill_lift = skill_wr.map_or_else(
                || (0.62 - 0.045 * ((p_count - 2) as f64)).clamp(0.25, 0.75),
                |wr| ((wr - baseline_chance) / (1.0 - baseline_chance)).clamp(0.0, 1.0),
            );

            let downtime_penalty = ((f64::from(mean_wait_sec) - 125.0) / 110.0).clamp(0.0, 1.0);
            let duration_penalty = ((f64::from(estimated_minutes) - 35.0) / 45.0).clamp(0.0, 1.0);
            let sd_deadlock_penalty = (1.8 * sd_rate + 3.0 * dl_rate).clamp(0.0, 1.0);
            let two_player_solitaire_tax = if p_count == 2 {
                match ruleset.two_player_mode {
                    TwoPlayerMode::Standard => 0.11,
                    TwoPlayerMode::TwinExplorersMin | TwoPlayerMode::TwinExplorersSum => 0.04,
                }
            } else {
                0.0
            };
            let crowd_chaos_tax = if p_count >= 5 {
                0.12 * ((p_count - 4) as f64)
                    * if ruleset.command_mode == CommandMode::PositionalOnly {
                        0.85
                    } else {
                        1.25
                    }
            } else {
                0.0
            };

            let quality = (0.78 + 0.22 * skill_lift
                - 0.34 * downtime_penalty
                - 0.24 * duration_penalty
                - 0.48 * sd_deadlock_penalty
                - two_player_solitaire_tax
                - crowd_chaos_tax)
                .clamp(0.04, 0.96);

            let pct_not_rec = round4(((1.0 - quality) * 100.0 * 0.92).clamp(2.0, 92.0));
            let remaining = 100.0 - pct_not_rec;
            let best_share = ((quality - 0.42)
                * 1.35
                * if p_count == 3 || p_count == 4 {
                    1.12
                } else {
                    0.85
                })
            .clamp(0.05, 0.76);
            let pct_best = round4(remaining * best_share);
            let pct_rec = round4((100.0 - pct_not_rec - pct_best).max(0.0));

            let approval = pct_best + pct_rec;
            let verdict = if pct_best >= 42.0 && approval >= 80.0 {
                "best"
            } else if approval >= 68.0 {
                "recommended"
            } else if approval >= 48.0 {
                "situational"
            } else {
                "not_recommended"
            };

            BggPlayerCountPollRow {
                p: p_count,
                min: estimated_minutes,
                wait_sec: mean_wait_sec,
                best: pct_best,
                rec: pct_rec,
                not_rec: pct_not_rec,
                verdict,
            }
        })
        .collect()
}
