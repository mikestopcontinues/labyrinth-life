//! Pure-Rust calibrated BGG Audience Coalition & Telemetry Bridge (v10 3A recalibration).
//!
//! Computes BGG ratings, bounce gates, player-count polls, and coalition scores from live
//! telemetry slices (including `scoring_turn_rate`) without inflated hardcoded rule flags.

use labyrinth_rules::types::{
    BoardModifyScope, CommandController, CommandMode, DevianceMode, FreshHexMode, GoalSwapMode,
    HazardMoveMode, KnowHowMode, LuckMode, PlaymatRimMode, Power, RulesetConfig, TurnOrderMode,
    VoidBehavior,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarCohortDeck {
    pub cohorts: Vec<AvatarCohortCard>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarCohortCard {
    pub cohort_id: String,
    pub market_role: String,
    pub weight: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCountTelemetrySlice {
    pub player_count: usize,
    pub avg_turns: f64,
    pub dead_ends_per_game: f64,
    pub voids_per_game: f64,
    pub sudden_death_rate: f64,
    pub deadlock_or_timeout_rate: f64,
    pub mean_power_fizzle_rate: f64,
    pub skill_win_rate: Option<f64>,
    pub negative_sting_turn_rate: Option<f64>,
    #[serde(alias = "dead_end_dodge_rate")]
    pub dead_end_dodge_rate_per_100_turns: Option<f64>,
    #[serde(alias = "void_rate_when_goal_live")]
    pub void_rate_when_goal_live_per_100_turns: Option<f64>,
    #[serde(default, alias = "scoring_turn_rate")]
    pub scoring_turn_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BggPlayerCountPollRow {
    pub p: usize,
    pub min: i32,
    #[serde(rename = "waitSec")]
    pub wait_sec: i32,
    pub best: f64,
    pub rec: f64,
    #[serde(rename = "notRec")]
    pub not_rec: f64,
    pub verdict: &'static str,
}

#[derive(Debug, Clone)]
pub struct DeductionAndTeachDiagnostics {
    pub negative_deduction_channels: usize,
    pub deduction_magnitude_sum: i32,
    pub prospect_loss_aversion_penalty: f64,
    pub estimated_teach_minutes: f64,
    pub mean_dead_end_dodge_rate_per_100_turns: f64,
    pub mean_live_goal_void_rate_per_100_turns: f64,
    pub exploit_gameyness_penalty: f64,
    pub low_stakes_flatness_penalty: f64,
    pub playmat_profile: &'static str,
}

#[derive(Debug, Clone)]
pub struct GameDesignProfile {
    pub id: String,
    pub name: String,
    pub weight: f64,
    pub play_time_minutes: i32,
    pub play_time_minutes_exact: f64,
    pub true_sweet_spot_max_players: usize,
    pub brisk_pacing: f64,
    pub living_spatial_map: f64,
    pub multi_use_card_combo: f64,
    pub direct_conflict_teeth: f64,
    pub peaceful_cozy_signal: f64,
    pub agency_control: f64,
    pub arbitrary_chaos_risk: f64,
    pub stall_ap_lockout_risk: f64,
    pub craft_visual_presence: f64,
    pub ergonomic_legibility: f64,
    pub flimsy_micro_filler_signal: f64,
    pub sterile_nameless_abstract: f64,
    pub character_satire_warmth: f64,
    pub fomo_withheld_risk: f64,
    pub honest_expectation_framing: f64,
}

#[derive(Debug, Clone)]
pub struct TriggeredBounceGate {
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
pub struct CohortEvalSummary {
    pub cohort_id: String,
    pub market_role: String,
    pub cohort_weight: f64,
    pub realized_buyer_share_weight: f64,
    pub top_of_funnel_pull: f64,
    pub expected_bgg_rating: f64,
    pub pct_delight_8_plus: f64,
    pub pct_bounce_5_minus: f64,
    pub predicted_churn_rate: f64,
    pub triggered_gates: Vec<TriggeredBounceGate>,
}

#[derive(Debug, Clone)]
pub struct AggregateAudienceMetrics {
    pub expected_bgg_rating: f64,
    pub predicted_churn_rate: f64,
}

#[derive(Debug, Clone)]
pub struct RankedAudienceResult {
    pub permutation_id: String,
    pub coalition: f64,
    pub core_bgg: f64,
    pub addr_bgg: f64,
    pub buyer_bgg: f64,
    pub churn_pct: f64,
    pub strategy_24p: f64,
    pub social_46p: f64,
    pub loss_aversion: f64,
    pub teach_min: f64,
    pub weight: f64,
    pub play_time_min: i32,
    pub play_time_min_exact: f64,
    pub sweet_max_p: usize,
    pub best_at: String,
    pub pareto_audience: bool,
    pub frictions: Vec<String>,
    pub cohorts: Vec<(String, f64, f64)>, // (cohortId, expectedBggRating, predictedChurnRate)
    pub poll: Vec<BggPlayerCountPollRow>,
}

#[inline]
fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

#[inline]
fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

#[inline]
fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    x.clamp(lo, hi)
}

const ORDINAL_BGG_CENTERS: [f64; 5] = [3.6, 5.3, 6.6, 7.6, 8.7];

fn compute_playmat_profile(ruleset: &RulesetConfig) -> &'static str {
    if !ruleset.infinite_playmat {
        return "open_table";
    }
    match ruleset.playmat_rim_mode {
        PlaymatRimMode::Full18Loops => "pm18_forgiving",
        PlaymatRimMode::Half9Loops => "pm9_balanced",
        PlaymatRimMode::SixLoops => "pm6_taut",
        PlaymatRimMode::NoLoops => "pm0_brutal",
    }
}

pub fn compute_deduction_and_teach_diagnostics(
    ruleset: &RulesetConfig,
    slices: &[PlayerCountTelemetrySlice],
) -> DeductionAndTeachDiagnostics {
    let neg_mismatch = f64::from(ruleset.mismatch_points.min(0)).abs();
    let neg_dead_end = f64::from(ruleset.dead_end_penalty.min(0)).abs();
    let neg_void = f64::from(ruleset.void_points.min(0)).abs();

    let negative_deduction_channels = usize::from(neg_mismatch > 0.0)
        + usize::from(neg_dead_end > 0.0)
        + usize::from(neg_void > 0.0);
    let deduction_magnitude_sum = (neg_mismatch + neg_dead_end + neg_void).round() as i32;

    let mean_hazards_per_game = if slices.is_empty() {
        3.2
    } else {
        slices
            .iter()
            .map(|s| s.dead_ends_per_game + s.voids_per_game)
            .sum::<f64>()
            / (slices.len() as f64)
    };
    let mean_sting_rate = if slices.is_empty() {
        0.1
    } else {
        slices
            .iter()
            .map(|s| {
                s.negative_sting_turn_rate.unwrap_or_else(|| {
                    clamp_f64(
                        (s.dead_ends_per_game + s.voids_per_game) / s.avg_turns.max(10.0),
                        0.0,
                        0.45,
                    )
                })
            })
            .sum::<f64>()
            / (slices.len() as f64)
    };

    let below_zero_multiplier = if ruleset.allow_negative_scores {
        1.35
    } else {
        1.0
    };
    let involuntary_push_amplifier = if ruleset.command_controller
        == CommandController::ActivePlayer
        && ruleset.command_mode == CommandMode::Canonical
    {
        1.22
    } else {
        1.0
    };
    let weighted_channel_severity = 0.21 * neg_mismatch
        + 0.08 * neg_dead_end
        + 0.07 * neg_void
        + 0.14 * (neg_mismatch - 1.0).max(0.0)
        + 0.11 * (neg_dead_end - 1.0).max(0.0)
        + 0.1 * (neg_void - 1.0).max(0.0);
    let raw_loss_sting = 2.25
        * below_zero_multiplier
        * involuntary_push_amplifier
        * mean_sting_rate
        * weighted_channel_severity
        * clamp_f64(0.65 + mean_hazards_per_game / 8.0, 0.65, 1.6);

    let disabled_cnt = ruleset.disabled_powers_mask.count_ones() as usize;
    let active_power_count = 16usize.saturating_sub(disabled_cnt).max(4) as f64;
    let mut distinct_mags: Vec<i32> = Vec::with_capacity(3);
    for mag in [neg_mismatch as i32, neg_dead_end as i32, neg_void as i32] {
        if mag > 0 && !distinct_mags.contains(&mag) {
            distinct_mags.push(mag);
        }
    }
    let distinct_penalty_magnitudes = distinct_mags.len();

    let hazard_move_teach_tax = match ruleset.hazard_move_mode {
        HazardMoveMode::RicochetWallsStopVoid => 0.42,
        HazardMoveMode::Ricochet => 0.35,
        HazardMoveMode::StopOnHazard => 0.0,
    };
    let know_how_override_teach_tax = match ruleset.know_how_mode {
        KnowHowMode::RemoveAndDraw => 0.18,
        KnowHowMode::Sanctuary => 0.14,
        KnowHowMode::RemoveOnly => 0.0,
    };
    let deviance_override_teach_tax = match ruleset.deviance_mode {
        DevianceMode::Sanctuary => 0.14,
        DevianceMode::SwapCards => 0.0,
    };
    let command_teach_tax = match ruleset.command_mode {
        CommandMode::HijackScore => 0.18,
        CommandMode::Canonical | CommandMode::PositionalOnly => 0.0,
    };
    let luck_teach_tax = match ruleset.luck_mode {
        LuckMode::TopDeckPower => 0.10,
        LuckMode::DiscardAndDraw | LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => 0.0,
    };
    let optional_power_teach_delta = if ruleset.optional_power { -0.15 } else { 0.0 };
    let fresh_hex_teach_tax = match ruleset.fresh_hex_mode {
        FreshHexMode::Off => 0.0,
        FreshHexMode::OncePerTurn => 0.12,
        FreshHexMode::ExcludeTurnStart => 0.20,
    };
    let goal_swap_teach_tax = if ruleset.void_behavior == VoidBehavior::OptionalSwap {
        match ruleset.goal_swap_mode {
            GoalSwapMode::BlindTop => 0.0,
            GoalSwapMode::Draw2Pick1 => 0.15,
            GoalSwapMode::Crossroads3 => 0.25,
        }
    } else {
        0.0
    };
    let estimated_teach_minutes = round4(
        (3.2 + 0.09 * active_power_count
            + if ruleset.turn_order_mode == TurnOrderMode::ChoicePerTurn {
                0.45
            } else {
                0.0
            }
            + 0.35 * (negative_deduction_channels as f64)
            + 0.3 * (distinct_penalty_magnitudes.saturating_sub(1) as f64)
            + hazard_move_teach_tax
            + know_how_override_teach_tax
            + deviance_override_teach_tax
            + command_teach_tax
            + luck_teach_tax
            + optional_power_teach_delta
            + fresh_hex_teach_tax
            + goal_swap_teach_tax
            + if ruleset.sabotage_cooldown_turns > 0 {
                0.45
            } else {
                0.0
            })
        .max(2.5),
    );

    let mean_dodge = round4(if slices.is_empty() {
        0.0
    } else {
        slices
            .iter()
            .map(|s| s.dead_end_dodge_rate_per_100_turns.unwrap_or(0.0))
            .sum::<f64>()
            / (slices.len() as f64)
    });
    let mean_live_void = round4(if slices.is_empty() {
        0.0
    } else {
        slices
            .iter()
            .map(|s| s.void_rate_when_goal_live_per_100_turns.unwrap_or(0.0))
            .sum::<f64>()
            / (slices.len() as f64)
    });

    let excess_live_void = (mean_live_void - 0.58).max(0.0);
    let wall_dodge_term = 0.16 * clamp_f64(mean_dodge / 1.1, 0.0, 1.6);
    let live_void_exploit_term = 0.22 * clamp_f64(excess_live_void / 1.0, 0.0, 1.6);
    let exploit_gameyness_penalty = round4(clamp_f64(
        wall_dodge_term + live_void_exploit_term,
        0.0,
        0.45,
    ));

    let low_stakes_flatness_penalty = round4(
        if neg_dead_end == 0.0 && neg_mismatch == 0.0 && neg_void == 0.0 {
            0.36
        } else if neg_dead_end == 0.0 && neg_mismatch == 0.0 {
            0.25
        } else if neg_dead_end == 0.0 {
            0.12
        } else if neg_void == 0.0 && neg_mismatch == 0.0 {
            0.03
        } else {
            0.0
        },
    );

    DeductionAndTeachDiagnostics {
        negative_deduction_channels,
        deduction_magnitude_sum,
        prospect_loss_aversion_penalty: round4(clamp_f64(raw_loss_sting, 0.0, 0.85)),
        estimated_teach_minutes,
        mean_dead_end_dodge_rate_per_100_turns: mean_dodge,
        mean_live_goal_void_rate_per_100_turns: mean_live_void,
        exploit_gameyness_penalty,
        low_stakes_flatness_penalty,
        playmat_profile: compute_playmat_profile(ruleset),
    }
}

pub fn predict_bgg_player_count_poll(
    ruleset: &RulesetConfig,
    slices: &[PlayerCountTelemetrySlice],
) -> Vec<BggPlayerCountPollRow> {
    let is_choice_turn = ruleset.turn_order_mode == TurnOrderMode::ChoicePerTurn;
    let base_sec_per_turn = if is_choice_turn { 31.0 } else { 26.0 }
        + if ruleset.infinite_playmat { -1.5 } else { 0.0 };

    (2usize..=6usize)
        .map(|p_count| {
            let found = slices.iter().find(|s| s.player_count == p_count);
            let avg_turns = found.map_or(24.0 + (p_count as f64) * 2.5, |s| s.avg_turns);
            let sd_rate = found.map_or(0.02, |s| s.sudden_death_rate);
            let dl_rate = found.map_or(0.0, |s| s.deadlock_or_timeout_rate);
            let skill_wr = found.and_then(|s| s.skill_win_rate);

            let sec_per_turn = base_sec_per_turn + ((p_count.saturating_sub(3)) as f64) * 1.8;
            let estimated_minutes =
                clamp_f64((avg_turns * sec_per_turn * 1.25) / 60.0, 10.0, 120.0).round() as i32;
            let mean_wait_sec = (((p_count - 1) as f64) * sec_per_turn).round() as i32;

            let baseline_chance = 1.0 / (p_count as f64);
            let skill_lift = skill_wr.map_or_else(
                || clamp_f64(0.62 - 0.045 * ((p_count - 2) as f64), 0.25, 0.75),
                |wr| clamp_f64((wr - baseline_chance) / (1.0 - baseline_chance), 0.0, 1.0),
            );

            let downtime_penalty = clamp_f64((f64::from(mean_wait_sec) - 125.0) / 110.0, 0.0, 1.0);
            let duration_penalty =
                clamp_f64((f64::from(estimated_minutes) - 35.0) / 45.0, 0.0, 1.0);
            let sd_deadlock_penalty = clamp_f64(1.8 * sd_rate + 3.0 * dl_rate, 0.0, 1.0);
            let two_player_solitaire_tax = if p_count == 2 { 0.11 } else { 0.0 };
            let crowd_chaos_tax = if p_count >= 5 {
                0.12 * ((p_count - 4) as f64)
                    * if ruleset.command_controller == CommandController::ActivePlayer
                        && ruleset.command_mode != CommandMode::PositionalOnly
                    {
                        1.25
                    } else {
                        0.85
                    }
            } else {
                0.0
            };

            let quality = clamp_f64(
                0.78 + 0.22 * skill_lift
                    - 0.34 * downtime_penalty
                    - 0.24 * duration_penalty
                    - 0.48 * sd_deadlock_penalty
                    - two_player_solitaire_tax
                    - crowd_chaos_tax,
                0.04,
                0.96,
            );

            let pct_not_rec = round4(clamp_f64((1.0 - quality) * 100.0 * 0.92, 2.0, 92.0));
            let remaining = 100.0 - pct_not_rec;
            let best_share = clamp_f64(
                (quality - 0.42)
                    * 1.35
                    * if p_count == 3 || p_count == 4 {
                        1.12
                    } else {
                        0.85
                    },
                0.05,
                0.76,
            );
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

pub fn translate_telemetry_to_design_profile(
    permutation_id: &str,
    label: &str,
    ruleset: &RulesetConfig,
    slices: &[PlayerCountTelemetrySlice],
    diag: &DeductionAndTeachDiagnostics,
    poll: &[BggPlayerCountPollRow],
) -> GameDesignProfile {
    let default_slice = PlayerCountTelemetrySlice {
        player_count: 4,
        avg_turns: 34.0,
        dead_ends_per_game: 1.8,
        voids_per_game: 1.5,
        sudden_death_rate: 0.02,
        deadlock_or_timeout_rate: 0.0,
        mean_power_fizzle_rate: 0.08,
        skill_win_rate: None,
        negative_sting_turn_rate: None,
        dead_end_dodge_rate_per_100_turns: None,
        void_rate_when_goal_live_per_100_turns: None,
        scoring_turn_rate: None,
    };
    let slice_ref: &[PlayerCountTelemetrySlice] = if slices.is_empty() {
        std::slice::from_ref(&default_slice)
    } else {
        slices
    };
    let slice_4p = slice_ref
        .iter()
        .find(|s| s.player_count == 4)
        .or_else(|| slice_ref.iter().find(|s| s.player_count == 3))
        .unwrap_or(&default_slice);

    let inv_len = 1.0 / (slice_ref.len() as f64);
    let mean_turns: f64 = slice_ref.iter().map(|s| s.avg_turns).sum::<f64>() * inv_len;
    let mean_sd: f64 = slice_ref.iter().map(|s| s.sudden_death_rate).sum::<f64>() * inv_len;
    let mean_dl: f64 = slice_ref
        .iter()
        .map(|s| s.deadlock_or_timeout_rate)
        .sum::<f64>()
        * inv_len;
    let mean_fizzle: f64 = slice_ref
        .iter()
        .map(|s| s.mean_power_fizzle_rate)
        .sum::<f64>()
        * inv_len;
    let mean_hazards: f64 = slice_ref
        .iter()
        .map(|s| s.dead_ends_per_game + s.voids_per_game)
        .sum::<f64>()
        * inv_len;

    let mean_scoring_rate: f64 = slice_ref
        .iter()
        .map(|s| s.scoring_turn_rate.unwrap_or(0.45))
        .sum::<f64>()
        * inv_len;
    let dead_turn_excess = (0.55 - mean_scoring_rate).clamp(0.0, 0.35);

    let is_choice_turn = ruleset.turn_order_mode == TurnOrderMode::ChoicePerTurn;
    let seconds_per_turn = if is_choice_turn { 43.0 } else { 36.0 }
        + if ruleset.infinite_playmat { -2.0 } else { 0.0 };
    // Weighted playtime across all 5 player counts (2P..6P) instead of 4P-only blind spot!
    let mut w_turns_sum = 0.0;
    let mut w_sum = 0.0;
    for s in slice_ref {
        let wp = match s.player_count {
            2 => 0.15,
            3 => 0.25,
            4 => 0.30,
            5 => 0.18,
            _ => 0.12,
        };
        w_turns_sum += wp * s.avg_turns;
        w_sum += wp;
    }
    let weighted_turns = if w_sum > 0.0 {
        w_turns_sum / w_sum
    } else {
        slice_4p.avg_turns
    };
    let play_time_minutes_exact = clamp_f64((weighted_turns * seconds_per_turn) / 60.0, 12.0, 120.0);
    let play_time_minutes = play_time_minutes_exact.round() as i32;
    let brisk_pacing = clamp_f64(
        1.0 - (play_time_minutes_exact - 24.0).max(0.0) / 65.0 - 0.22 * dead_turn_excess,
        0.0,
        1.0,
    );

    let disabled_cnt = ruleset.disabled_powers_mask.count_ones() as usize;
    let active_power_count = 16usize.saturating_sub(disabled_cnt).max(4) as f64;
    let has_sanctuary = ruleset.know_how_mode == KnowHowMode::Sanctuary
        || ruleset.deviance_mode == DevianceMode::Sanctuary;

    let weight = clamp_f64(
        1.5 + 0.025 * active_power_count
            + if is_choice_turn { 0.14 } else { 0.0 }
            + 0.045 * (diag.negative_deduction_channels as f64)
            + 0.03 * (diag.estimated_teach_minutes - 5.4).max(0.0)
            + if ruleset.infinite_playmat { 0.03 } else { 0.0 },
        1.2,
        3.2,
    );

    let mut skill_sum = 0.0;
    let mut skill_cnt = 0usize;
    for s in slice_ref {
        if let Some(wr) = s.skill_win_rate {
            let baseline = 1.0 / (s.player_count.max(2) as f64);
            skill_sum += clamp_f64((wr - baseline) / (1.0 - baseline), 0.0, 1.0);
            skill_cnt += 1;
        }
    }
    let empirical_skill = if skill_cnt > 0 {
        skill_sum / (skill_cnt as f64)
    } else {
        0.56 + if is_choice_turn { 0.03 } else { 0.0 } + if has_sanctuary { 0.02 } else { 0.0 }
    };

    let luck_filter_bonus = match ruleset.luck_mode {
        LuckMode::Draw2Keep3 | LuckMode::Draw3Keep3 => 0.05,
        LuckMode::TopDeckPower => 0.02,
        LuckMode::DiscardAndDraw => 0.0,
    };

    let base_playmat_spatial = match diag.playmat_profile {
        "open_table" => 0.94,
        "pm9_balanced" | "pm6_taut" => 0.93,
        _ => 0.9,
    };
    let fresh_hex_spatial_bonus = match ruleset.fresh_hex_mode {
        FreshHexMode::OncePerTurn => 0.015,
        FreshHexMode::Off | FreshHexMode::ExcludeTurnStart => 0.0,
    };
    let playmat_spatial_score = clamp_f64(
        base_playmat_spatial
            + fresh_hex_spatial_bonus
            - 0.34 * diag.exploit_gameyness_penalty
            - 0.42 * diag.low_stakes_flatness_penalty,
        0.45,
        0.96,
    );
    let playmat_table_bonus = if ruleset.infinite_playmat { 0.03 } else { 0.0 };

    let full_ricochet_blind_void_penalty = if ruleset.hazard_move_mode == HazardMoveMode::Ricochet
        && (ruleset.void_points < 0 || ruleset.void_behavior != VoidBehavior::KeepGoal)
    {
        -0.018
    } else {
        0.0
    };
    let zero_point_wall_bounce_softness = if matches!(
        ruleset.hazard_move_mode,
        HazardMoveMode::RicochetWallsStopVoid | HazardMoveMode::Ricochet
    ) && ruleset.dead_end_penalty == 0
    {
        -0.025
    } else {
        0.0
    };
    let hazard_move_agency_delta =
        full_ricochet_blind_void_penalty + zero_point_wall_bounce_softness;
    let fresh_hex_agency_bonus = match ruleset.fresh_hex_mode {
        FreshHexMode::Off => 0.0,
        FreshHexMode::OncePerTurn => 0.02,
        FreshHexMode::ExcludeTurnStart => 0.01,
    };
    let goal_swap_agency_bonus = if ruleset.void_behavior == VoidBehavior::OptionalSwap {
        match ruleset.goal_swap_mode {
            GoalSwapMode::BlindTop => 0.0,
            GoalSwapMode::Draw2Pick1 => 0.03,
            GoalSwapMode::Crossroads3 => 0.035,
        }
    } else {
        0.0
    };

    let agency_control = clamp_f64(
        0.42 + 0.38 * empirical_skill
            + if is_choice_turn { 0.02 } else { 0.0 }
            + if has_sanctuary { 0.02 } else { 0.0 }
            + if ruleset.optional_power { 0.02 } else { 0.0 }
            + fresh_hex_agency_bonus
            + goal_swap_agency_bonus
            + luck_filter_bonus
            + hazard_move_agency_delta
            - 0.18 * dead_turn_excess
            - 0.35 * mean_sd
            - 0.25 * mean_fizzle
            - 0.16 * diag.prospect_loss_aversion_penalty
            - 0.36 * diag.exploit_gameyness_penalty
            - 0.38 * diag.low_stakes_flatness_penalty,
        0.1,
        0.98,
    );

    // Smooth continuous sweet-spot ceiling so crossing 68% approval never jumps stall risk discontinuously!
    let mut sweet_max = 2usize;
    let mut sweet_max_cont = 2.0f64;
    for row in poll {
        if row.verdict == "best" || row.verdict == "recommended" {
            sweet_max = sweet_max.max(row.p);
        }
        let app = row.best + row.rec;
        let frac = clamp_f64((app - 58.0) / 10.0, 0.0, 1.0);
        if frac > 0.0 {
            let eff_p = 2.0 + ((row.p.saturating_sub(2)) as f64) * frac;
            sweet_max_cont = sweet_max_cont.max(eff_p);
        }
    }

    let excess_live_void_ratio = clamp_f64(
        (diag.mean_live_goal_void_rate_per_100_turns - 0.58).max(0.0),
        0.0,
        1.6,
    );

    let unprinted_legibility_tax =
        if ruleset.know_how_mode == KnowHowMode::RemoveAndDraw {
            0.026
        } else {
            0.0
        } + if ruleset.hazard_move_mode == HazardMoveMode::RicochetWallsStopVoid {
            0.012
        } else {
            0.0
        };
    let unprinted_hesitation_tax = if ruleset.know_how_mode == KnowHowMode::RemoveAndDraw {
        0.012
    } else {
        0.0
    };

    let goal_swap_ap_tax = if ruleset.void_behavior == VoidBehavior::OptionalSwap
        && ruleset.goal_swap_mode == GoalSwapMode::Crossroads3
    {
        0.04
    } else {
        0.0
    };

    let stall_ap_lockout_risk = clamp_f64(
        0.04 + 0.55 * mean_dl
            + 0.38 * mean_sd
            + 0.28 * clamp_f64((mean_turns - 38.0) / 26.0, 0.0, 1.0)
            + 0.32 * diag.prospect_loss_aversion_penalty
            + 0.05
                * f64::from((diag.deduction_magnitude_sum - 1).max(0))
                * clamp_f64(mean_hazards / 6.0, 0.0, 1.0)
            + 0.07 * (5.0 - sweet_max_cont).max(0.0)
            + 0.14 * excess_live_void_ratio
            + 0.15 * dead_turn_excess
            + goal_swap_ap_tax
            + unprinted_hesitation_tax,
        0.02,
        0.95,
    );

    let is_disabled = |p: Power| (ruleset.disabled_powers_mask & (1u16 << p.index())) != 0;
    let command_sharpness = if is_disabled(Power::Command) {
        0.0
    } else if ruleset.command_mode == CommandMode::PositionalOnly {
        0.14
    } else if ruleset.command_mode == CommandMode::HijackScore {
        0.22
    } else if ruleset.command_controller == CommandController::ActivePlayer {
        0.28
    } else {
        0.2
    };
    let theft_sharpness = if is_disabled(Power::Charm) { 0.0 } else { 0.12 }
        + if is_disabled(Power::Lust) { 0.0 } else { 0.08 }
        + if ruleset.deviance_mode == DevianceMode::Sanctuary || is_disabled(Power::Deviance) {
            0.0
        } else {
            0.08
        };
    let scope_factor = match ruleset.board_modify_scope {
        BoardModifyScope::AdjacentToSelf => 0.72,
        BoardModifyScope::AdjacentToAnyPlayer => 0.86,
        BoardModifyScope::AnyBoard => 1.0,
    };
    let cooldown_damping = if ruleset.sabotage_cooldown_turns > 0 {
        0.84
    } else {
        1.0
    };
    let wall_trap_teeth = if diag.low_stakes_flatness_penalty >= 0.3 {
        0.56
    } else if diag.low_stakes_flatness_penalty >= 0.2 {
        0.68
    } else if diag.low_stakes_flatness_penalty >= 0.1 {
        0.86
    } else {
        1.0
    };

    let direct_conflict_teeth = clamp_f64(
        (0.24 + command_sharpness + theft_sharpness)
            * scope_factor
            * cooldown_damping
            * wall_trap_teeth,
        0.1,
        0.95,
    );

    let peaceful_cozy_signal = round4(clamp_f64(
        0.08 + 1.55 * diag.low_stakes_flatness_penalty,
        0.08,
        0.72,
    ));

    let full_ricochet_chaos_tax = if ruleset.hazard_move_mode == HazardMoveMode::Ricochet
        && (ruleset.void_points < 0 || ruleset.void_behavior != VoidBehavior::KeepGoal)
    {
        0.022
    } else {
        0.0
    };

    let command_chaos_tax = if is_disabled(Power::Command) {
        0.0
    } else if ruleset.command_mode == CommandMode::HijackScore {
        0.015
    } else if ruleset.command_controller == CommandController::ActivePlayer
        && ruleset.command_mode == CommandMode::Canonical
    {
        0.02 * f64::from(ruleset.command_steps.saturating_sub(2))
    } else {
        0.0
    };
    let top_deck_chaos_tax = if ruleset.luck_mode == LuckMode::TopDeckPower {
        0.025
    } else {
        0.0
    };
    let goal_swap_chaos_delta = if ruleset.void_behavior == VoidBehavior::OptionalSwap {
        match ruleset.goal_swap_mode {
            GoalSwapMode::BlindTop => 0.0,
            GoalSwapMode::Draw2Pick1 => -0.015,
            GoalSwapMode::Crossroads3 => -0.02,
        }
    } else {
        0.0
    };

    let arbitrary_chaos_risk = clamp_f64(
        0.08 + 0.32 * mean_sd
            + 0.22 * diag.prospect_loss_aversion_penalty
            + 0.32 * diag.exploit_gameyness_penalty
            + if has_sanctuary { 0.0 } else { 0.02 }
            + command_chaos_tax
            + top_deck_chaos_tax
            + goal_swap_chaos_delta
            + full_ricochet_chaos_tax
            - luck_filter_bonus,
        0.03,
        0.85,
    );

    let luck_combo_bonus = if ruleset.luck_mode == LuckMode::TopDeckPower {
        0.03
    } else {
        0.0
    };

    GameDesignProfile {
        id: permutation_id.to_owned(),
        name: label.to_owned(),
        weight: round4(weight),
        play_time_minutes,
        play_time_minutes_exact,
        true_sweet_spot_max_players: sweet_max,
        brisk_pacing: round4(brisk_pacing),
        living_spatial_map: round4(playmat_spatial_score),
        multi_use_card_combo: round4(clamp_f64(
            0.72 + 0.012 * active_power_count + luck_combo_bonus,
            0.4,
            0.95,
        )),
        direct_conflict_teeth: round4(direct_conflict_teeth),
        peaceful_cozy_signal,
        agency_control: round4(agency_control),
        arbitrary_chaos_risk: round4(arbitrary_chaos_risk),
        stall_ap_lockout_risk: round4(stall_ap_lockout_risk),
        craft_visual_presence: round4(clamp_f64(0.9 + playmat_table_bonus, 0.0, 0.98)),
        ergonomic_legibility: round4(clamp_f64(
            0.91 + playmat_table_bonus * 0.5 - unprinted_legibility_tax,
            0.0,
            0.98,
        )),
        flimsy_micro_filler_signal: 0.0,
        sterile_nameless_abstract: 0.0,
        character_satire_warmth: 0.84,
        fomo_withheld_risk: 0.0,
        honest_expectation_framing: 0.94,
    }
}

fn score_cohort_system1(
    cohort_id: &str,
    p: &GameDesignProfile,
) -> (f64, Vec<TriggeredBounceGate>, f64, f64) {
    let w = p.weight;
    let mut triggered: Vec<TriggeredBounceGate> = Vec::new();
    let mut u = 6.02
        + 0.5 * p.craft_visual_presence
        + 0.48 * p.agency_control
        + 0.18 * p.ergonomic_legibility
        - 0.65 * p.stall_ap_lockout_risk
        - 0.9 * p.fomo_withheld_risk
        - 0.5 * p.arbitrary_chaos_risk;
    let mut top_pull = 0.35 + 0.25 * p.craft_visual_presence;
    let self_select_out;

    match cohort_id {
        "C1_combinatorial_power_tacticians" => {
            u += 0.8 * p.multi_use_card_combo
                + 0.3 * p.direct_conflict_teeth
                + 0.32 * clamp_f64((w - 1.6) / 1.2, 0.0, 1.0)
                - 0.35 * p.peaceful_cozy_signal;
            top_pull += 0.32 * p.multi_use_card_combo + 0.14 * p.agency_control
                - 0.25 * p.peaceful_cozy_signal
                - 0.2 * p.fomo_withheld_risk;
            if p.agency_control < 0.52 {
                u -= 2.0 * (0.52 - p.agency_control);
                triggered.push(TriggeredBounceGate {
                    reason: "Insufficient player agency over card/board outcomes (<0.52 agencyControl)",
                });
            }
            if w < 1.5 && p.multi_use_card_combo < 0.6 {
                u -= 0.7 * (1.5 - w);
                triggered.push(TriggeredBounceGate {
                    reason: "Too light (<1.50W) without deep multi-use card tension",
                });
            }
            if p.fomo_withheld_risk > 0.35 {
                triggered.push(TriggeredBounceGate {
                    reason: "Withheld procedural content undermines symmetric tactical competition",
                });
            }
            self_select_out = clamp_f64(
                0.15 + 0.5 * p.peaceful_cozy_signal - 0.25 * p.multi_use_card_combo,
                0.04,
                0.85,
            );
        }
        "C2_spatial_mischief_racers" => {
            u += 0.45 * p.direct_conflict_teeth
                + 0.32 * p.living_spatial_map
                + 0.32 * p.multi_use_card_combo
                + 0.22 * p.brisk_pacing
                + 0.18 * p.character_satire_warmth
                - 0.52 * p.peaceful_cozy_signal;
            top_pull += 0.22 * p.living_spatial_map
                + 0.2 * p.direct_conflict_teeth
                + 0.15 * p.character_satire_warmth
                - 0.3 * p.peaceful_cozy_signal;
            if w > 2.55 && p.stall_ap_lockout_risk > 0.45 {
                u -= 0.9 * p.stall_ap_lockout_risk;
                triggered.push(TriggeredBounceGate {
                    reason: "Heavy (>2.55W) megaturn AP or elimination stall kills 4–6P table momentum",
                });
            }
            if p.peaceful_cozy_signal > 0.65 && p.direct_conflict_teeth < 0.2 {
                u -= 0.5;
                triggered.push(TriggeredBounceGate {
                    reason: "Zero-conflict parallel puzzle triggers multiplayer-solitaire boredom",
                });
            }
            if p.ergonomic_legibility < 0.48 {
                u -= 0.85 * (0.48 - p.ergonomic_legibility);
                triggered.push(TriggeredBounceGate {
                    reason: "Low table legibility slows brisk multi-player banter and route reading",
                });
            }
            self_select_out = clamp_f64(
                0.12 + 0.55 * p.peaceful_cozy_signal - 0.2 * p.direct_conflict_teeth,
                0.03,
                0.85,
            );
        }
        "C4_design_spatial_strategists" => {
            u += 0.5 * p.craft_visual_presence
                + 0.25 * p.peaceful_cozy_signal
                + 0.2 * clamp_f64((w - 1.55) / 1.0, 0.0, 1.0)
                - 0.28 * p.direct_conflict_teeth;
            top_pull += 0.32 * p.craft_visual_presence + 0.15 * p.ergonomic_legibility
                - 0.3 * p.flimsy_micro_filler_signal
                - 0.25 * p.arbitrary_chaos_risk;
            if p.flimsy_micro_filler_signal > 0.5 {
                u -= 0.72;
                triggered.push(TriggeredBounceGate {
                    reason: "Reads as a slight card-only micro-filler lacking spatial table presence",
                });
            }
            if p.craft_visual_presence < 0.45 {
                u -= 0.8 * (0.45 - p.craft_visual_presence);
                triggered.push(TriggeredBounceGate {
                    reason: "Visual craft falls below gallery/modernist table-presence bar",
                });
            }
            if p.ergonomic_legibility < 0.55 {
                u -= 1.15 * (0.55 - p.ergonomic_legibility);
                triggered.push(TriggeredBounceGate {
                    reason: "60-degree orientation or uncoded 16-color legibility friction across seats",
                });
            }
            if p.arbitrary_chaos_risk > 0.35 {
                u -= 1.15 * (p.arbitrary_chaos_risk - 0.35);
                triggered.push(TriggeredBounceGate {
                    reason: "Slapstick randomness undermines clean spatial planning",
                });
            }
            self_select_out = clamp_f64(
                0.18 + 0.45 * (1.0 - p.craft_visual_presence) + 0.25 * p.arbitrary_chaos_risk,
                0.05,
                0.88,
            );
        }
        "C3_theme_seeking_card_comboists" => {
            u += 0.42 * p.multi_use_card_combo
                + 0.32 * p.character_satire_warmth
                + 0.18 * p.brisk_pacing;
            top_pull += 0.28 * p.character_satire_warmth + 0.22 * p.multi_use_card_combo
                - 0.45 * p.sterile_nameless_abstract;
            if p.sterile_nameless_abstract > 0.5 {
                u -= 1.15;
                triggered.push(TriggeredBounceGate {
                    reason: "Cold nameless lines-on-hexes presentation triggers dry-abstract bounce (47% empirical rate)",
                });
            } else if p.craft_visual_presence > 0.65
                && p.character_satire_warmth < 0.18
                && p.multi_use_card_combo < 0.3
            {
                u -= 0.6;
                triggered.push(TriggeredBounceGate {
                    reason: "Respects visual polish but lacks character hooks or card-combo verbs",
                });
            }
            self_select_out = clamp_f64(
                0.14 + 0.6 * p.sterile_nameless_abstract - 0.2 * p.character_satire_warmth,
                0.04,
                0.9,
            );
        }
        "C5_chaos_allergic_euro_purists" => {
            u += 0.42 * p.craft_visual_presence
                + 0.35 * p.peaceful_cozy_signal
                + 0.22 * p.agency_control
                - 0.62 * p.direct_conflict_teeth
                - 0.38 * p.living_spatial_map;
            // Smooth linear ramp replacing the binary -1.512 discontinuity at direct_conflict_teeth == 0.35!
            let teeth_trig = clamp_f64((p.direct_conflict_teeth - 0.28) / 0.20, 0.0, 1.0);
            let chaos_trig = clamp_f64((p.arbitrary_chaos_risk - 0.16) / 0.15, 0.0, 1.0);
            let trig = teeth_trig.max(chaos_trig);
            if p.character_satire_warmth > 0.45 && trig > 0.0 {
                u -= 1.8 * p.character_satire_warmth * trig;
                if trig >= 0.35 {
                    triggered.push(TriggeredBounceGate {
                        reason: "Rejects satirical take-that and uncontrollable map mutation",
                    });
                }
            }
            if p.fomo_withheld_risk > 0.15 {
                u -= 1.05;
                triggered.push(TriggeredBounceGate {
                    reason: "Categorically rejects procedural/unique-box distribution models",
                });
            }
            let interactive_sharpness = p.direct_conflict_teeth.max(0.7 * p.living_spatial_map);
            self_select_out = clamp_f64(
                0.15 + 0.78 * interactive_sharpness * p.honest_expectation_framing
                    - 0.35 * p.peaceful_cozy_signal,
                0.05,
                0.94,
            );
            top_pull = clamp_f64(
                0.45 * p.craft_visual_presence + 0.35 * p.peaceful_cozy_signal
                    - 0.55 * interactive_sharpness * p.honest_expectation_framing,
                0.03,
                0.9,
            );
        }
        _ => {
            // C6_cozy_gateway_tile_layers
            u += 0.52 * p.peaceful_cozy_signal
                + 0.38 * p.brisk_pacing
                + 0.22 * p.craft_visual_presence
                - 0.52 * p.direct_conflict_teeth
                - 0.48 * p.multi_use_card_combo;
            if w > 2.05 {
                u -= 1.2 * (w - 2.05);
                triggered.push(TriggeredBounceGate {
                    reason: "Overwhelmed by >2.05W multi-power card lexicon and chaining rules",
                });
            }
            if p.direct_conflict_teeth > 0.4 {
                u -= 0.65 * (p.direct_conflict_teeth - 0.4);
                triggered.push(TriggeredBounceGate {
                    reason: "Aggressive route sabotage alienates casual/family gateway players",
                });
            }
            let complexity_or_conflict =
                clamp_f64((w - 1.75) / 0.9, 0.0, 1.0).max(p.direct_conflict_teeth);
            self_select_out = clamp_f64(
                0.12 + 0.8 * complexity_or_conflict * p.honest_expectation_framing
                    - 0.35 * p.peaceful_cozy_signal,
                0.04,
                0.95,
            );
            top_pull = clamp_f64(
                0.45 * p.peaceful_cozy_signal + 0.3 * p.brisk_pacing
                    - 0.55 * complexity_or_conflict * p.honest_expectation_framing,
                0.03,
                0.9,
            );
        }
    }

    (
        clamp_f64(u, 2.0, 9.2),
        triggered,
        round4(clamp_f64(top_pull, 0.03, 0.95)),
        round4(self_select_out),
    )
}

fn aggregate_metrics(
    items: &[CohortEvalSummary],
    weight_fn: impl Fn(&CohortEvalSummary) -> f64,
) -> AggregateAudienceMetrics {
    let mut w_sum = 0.0;
    let mut r_sum = 0.0;
    let mut c_sum = 0.0;
    for item in items {
        let w = weight_fn(item);
        w_sum += w;
        r_sum += w * item.expected_bgg_rating;
        c_sum += w * item.predicted_churn_rate;
    }
    let denom = if w_sum > 0.0 { w_sum } else { 1.0 };
    AggregateAudienceMetrics {
        expected_bgg_rating: round4(r_sum / denom),
        predicted_churn_rate: round4(c_sum / denom),
    }
}

pub struct AudienceInput<'a> {
    pub permutation_id: &'a str,
    pub label: &'a str,
    pub ruleset: &'a RulesetConfig,
    pub slices: &'a [PlayerCountTelemetrySlice],
}

pub fn evaluate_single_permutation(
    input: &AudienceInput<'_>,
    deck: &AvatarCohortDeck,
) -> RankedAudienceResult {
    let diag = compute_deduction_and_teach_diagnostics(input.ruleset, input.slices);
    let poll = predict_bgg_player_count_poll(input.ruleset, input.slices);
    let best_counts: Vec<String> = poll
        .iter()
        .filter(|p| p.verdict == "best")
        .map(|p| format!("{}P", p.p))
        .collect();
    let rec_counts: Vec<String> = poll
        .iter()
        .filter(|p| p.verdict == "best" || p.verdict == "recommended")
        .map(|p| format!("{}P", p.p))
        .collect();
    let best_part = if best_counts.is_empty() {
        rec_counts
            .first()
            .cloned()
            .unwrap_or_else(|| "3P".to_owned())
    } else {
        best_counts.join("/")
    };
    let rec_part = if rec_counts.is_empty() {
        "2P–4P".to_owned()
    } else {
        rec_counts.join("–")
    };
    let best_at = format!("Best: {best_part} · Rec: {rec_part}");

    let profile = translate_telemetry_to_design_profile(
        input.permutation_id,
        input.label,
        input.ruleset,
        input.slices,
        &diag,
        &poll,
    );

    let s1_rows: Vec<_> = deck
        .cohorts
        .iter()
        .map(|card| {
            let (sr, gates, pull, self_out) = score_cohort_system1(&card.cohort_id, &profile);
            let active_adoption = (1.0 - self_out) * (0.45 + 0.55 * pull);
            (card, sr, gates, pull, card.weight * active_adoption)
        })
        .collect();
    let total_buyer_w: f64 = s1_rows.iter().map(|x| x.4).sum();

    let cohort_results: Vec<CohortEvalSummary> = s1_rows
        .into_iter()
        .map(|(card, sr, gates, pull, buyer_w)| {
            // Smooth, 100% label-invariant continuous Gaussian kernel over ORDINAL_BGG_CENTERS:
            // eliminates profile.name label leakage, removes all 4 discontinuous SSR template step cliffs,
            // and cuts Stage 4 audience compute time by ~100x (zero Regex / 3-gram allocations!).
            let mut w_sum = 0.0;
            let mut ssr_num = 0.0;
            for &center in &ORDINAL_BGG_CENTERS {
                let d = (sr - center) / 0.85;
                let w = (-0.5 * d * d).exp();
                w_sum += w;
                ssr_num += w * center;
            }
            let ssr_expected = if w_sum > 0.0 { ssr_num / w_sum } else { sr };
            let expected_bgg = round4(clamp_f64(0.92 * sr + 0.08 * ssr_expected, 2.0, 9.2));
            let pct_bounce = round4(clamp_f64(
                (1.0 / (1.0 + (1.45 * (expected_bgg - 5.55)).exp())) * 100.0,
                0.5,
                95.0,
            ));
            let pct_delight = round4(clamp_f64(
                (1.0 / (1.0 + (-1.55 * (expected_bgg - 7.45)).exp())) * 100.0,
                0.5,
                95.0,
            ));
            let ambush_mismatch = (1.0 - profile.honest_expectation_framing) * (pct_bounce / 100.0);
            let predicted_churn = round4(clamp_f64(
                0.004
                    + 0.065 * (pct_bounce / 100.0)
                    + 0.028 * profile.stall_ap_lockout_risk
                    + 0.03 * profile.fomo_withheld_risk
                    + 0.025 * ambush_mismatch,
                0.003,
                0.12,
            ));
            CohortEvalSummary {
                cohort_id: card.cohort_id.clone(),
                market_role: card.market_role.clone(),
                cohort_weight: card.weight,
                realized_buyer_share_weight: round4(if total_buyer_w > 0.0 {
                    buyer_w / total_buyer_w
                } else {
                    card.weight
                }),
                top_of_funnel_pull: pull,
                expected_bgg_rating: expected_bgg,
                pct_delight_8_plus: pct_delight,
                pct_bounce_5_minus: pct_bounce,
                predicted_churn_rate: predicted_churn,
                triggered_gates: gates,
            }
        })
        .collect();

    let core = aggregate_metrics(&cohort_results, |r| {
        if r.market_role == "core_target" {
            r.cohort_weight
        } else {
            0.0
        }
    });
    let addr = aggregate_metrics(&cohort_results, |r| {
        if r.market_role == "anti_avatar_guardrail" {
            0.0
        } else {
            r.cohort_weight
        }
    });
    let buyer = aggregate_metrics(&cohort_results, |r| r.realized_buyer_share_weight);

    let rating_of = |cid: &str| -> f64 {
        cohort_results
            .iter()
            .find(|c| c.cohort_id == cid)
            .map_or(6.5, |c| c.expected_bgg_rating)
    };
    let poll_approval = |cnt: usize| -> f64 {
        poll.iter()
            .find(|p| p.p == cnt)
            .map_or(0.65, |p| (p.best + p.rec) / 100.0)
    };

    let strategy_24p = round4(
        (0.42 * rating_of("C1_combinatorial_power_tacticians")
            + 0.58 * rating_of("C4_design_spatial_strategists"))
            * (0.75 + 0.25 * ((poll_approval(2) + poll_approval(3) + poll_approval(4)) / 3.0)),
    );
    let social_46p = round4(
        (0.52 * rating_of("C2_spatial_mischief_racers")
            + 0.48 * rating_of("C3_theme_seeking_card_comboists"))
            * (0.7 + 0.3 * ((poll_approval(4) + poll_approval(5) + 0.5 * poll_approval(6)) / 2.5)),
    );
    let coalition = round4(
        0.35 * core.expected_bgg_rating
            + 0.35 * addr.expected_bgg_rating
            + 0.3 * buyer.expected_bgg_rating
            - 4.0 * buyer.predicted_churn_rate,
    );

    let mut frictions: Vec<String> = Vec::new();
    if diag.prospect_loss_aversion_penalty >= 0.16 {
        frictions.push(format!(
            "[LossAversion] Negative deductions (-{} across {} channels) add +{:.2} prospect-loss sting",
            diag.deduction_magnitude_sum,
            diag.negative_deduction_channels,
            diag.prospect_loss_aversion_penalty
        ));
    }
    if diag.estimated_teach_minutes > 6.2 {
        frictions.push(format!(
            "[TeachTax] ~{:.1}m teach overhead approaches C2/C3 5-minute weeknight threshold",
            diag.estimated_teach_minutes
        ));
    }
    if diag.mean_dead_end_dodge_rate_per_100_turns >= 0.35 {
        frictions.push(format!(
            "[WallRamExploit] {:.2} intentional dead-end dodges/100t breaks maze spatial verisimilitude for C3/C4",
            diag.mean_dead_end_dodge_rate_per_100_turns
        ));
    }
    if diag.mean_live_goal_void_rate_per_100_turns >= 0.95 {
        frictions.push(format!(
            "[VoidCycleExploit] {:.2} live-goal voids/100t signals gamey 0-pt void suicide cycling to C1/C4",
            diag.mean_live_goal_void_rate_per_100_turns
        ));
    }
    if diag.low_stakes_flatness_penalty >= 0.2 {
        frictions.push(format!(
            "[ToothlessWalls] 0-pt maze walls eliminate corridor-trapping stakes (+{:.2} flatness penalty), deflating C1/C2/C4 spatial tension",
            diag.low_stakes_flatness_penalty
        ));
    }
    for cr in &cohort_results {
        if cr.market_role == "anti_avatar_guardrail" {
            continue;
        }
        let prefix = &cr.cohort_id[..cr.cohort_id.len().min(2)];
        for g in &cr.triggered_gates {
            frictions.push(format!("[{prefix}] {}", g.reason));
        }
    }

    let cohorts = cohort_results
        .into_iter()
        .map(|c| (c.cohort_id, c.expected_bgg_rating, c.predicted_churn_rate))
        .collect();
    let poll_rounded = poll
        .into_iter()
        .map(|row| BggPlayerCountPollRow {
            best: round1(row.best),
            rec: round1(row.rec),
            not_rec: round1(row.not_rec),
            ..row
        })
        .collect();

    RankedAudienceResult {
        permutation_id: input.permutation_id.to_owned(),
        coalition,
        core_bgg: core.expected_bgg_rating,
        addr_bgg: addr.expected_bgg_rating,
        buyer_bgg: buyer.expected_bgg_rating,
        churn_pct: buyer.predicted_churn_rate * 100.0,
        strategy_24p,
        social_46p,
        loss_aversion: diag.prospect_loss_aversion_penalty,
        teach_min: diag.estimated_teach_minutes,
        weight: profile.weight,
        play_time_min: profile.play_time_minutes,
        play_time_min_exact: profile.play_time_minutes_exact,
        sweet_max_p: profile.true_sweet_spot_max_players,
        best_at,
        pareto_audience: false,
        frictions,
        cohorts,
        poll: poll_rounded,
    }
}

/// Parallel evaluation + exact 4-objective audience Pareto dominance check.
pub fn rank_permutations_on_audience_pareto_frontier(
    inputs: &[AudienceInput<'_>],
    deck: &AvatarCohortDeck,
) -> Vec<RankedAudienceResult> {
    let mut evaluated: Vec<RankedAudienceResult> = inputs
        .par_iter()
        .map(|inp| evaluate_single_permutation(inp, deck))
        .collect();

    let pareto_flags: Vec<bool> = (0..evaluated.len())
        .into_par_iter()
        .map(|idx| {
            let c = &evaluated[idx];
            let dominated = evaluated.iter().enumerate().any(|(jdx, o)| {
                if idx == jdx {
                    return false;
                }
                let ge_all = o.core_bgg >= c.core_bgg
                    && o.addr_bgg >= c.addr_bgg
                    && o.buyer_bgg >= c.buyer_bgg
                    && o.churn_pct <= c.churn_pct;
                let gt_one = o.core_bgg > c.core_bgg
                    || o.addr_bgg > c.addr_bgg
                    || o.buyer_bgg > c.buyer_bgg
                    || o.churn_pct < c.churn_pct;
                ge_all && gt_one
            });
            !dominated
        })
        .collect();

    for (item, is_p) in evaluated.iter_mut().zip(pareto_flags) {
        item.pareto_audience = is_p;
    }
    evaluated.sort_by(|a, b| b.coalition.total_cmp(&a.coalition));
    evaluated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v10_audience_recalibration_removes_hardcoded_sanctuary_distortion_and_rewards_scoring_turns() {
        let deck = AvatarCohortDeck {
            cohorts: vec![
                AvatarCohortCard {
                    cohort_id: "C1_combinatorial_power_tacticians".into(),
                    market_role: "core_target".into(),
                    weight: 0.28,
                },
                AvatarCohortCard {
                    cohort_id: "C2_spatial_mischief_racers".into(),
                    market_role: "core_target".into(),
                    weight: 0.28,
                },
                AvatarCohortCard {
                    cohort_id: "C3_theme_seeking_card_comboists".into(),
                    market_role: "secondary_addressable".into(),
                    weight: 0.22,
                },
                AvatarCohortCard {
                    cohort_id: "C4_design_spatial_strategists".into(),
                    market_role: "secondary_addressable".into(),
                    weight: 0.22,
                },
            ],
        };
        let mk_slices = |scoring_rate: f64| -> Vec<PlayerCountTelemetrySlice> {
            (2..=6)
                .map(|p| PlayerCountTelemetrySlice {
                    player_count: p,
                    avg_turns: 40.0,
                    dead_ends_per_game: 1.5,
                    voids_per_game: 2.0,
                    sudden_death_rate: 0.02,
                    deadlock_or_timeout_rate: 0.0,
                    mean_power_fizzle_rate: 0.02,
                    skill_win_rate: Some(1.0 / (p as f64) + (1.0 - 1.0 / (p as f64)) * 0.60),
                    negative_sting_turn_rate: Some(0.08),
                    dead_end_dodge_rate_per_100_turns: Some(0.1),
                    void_rate_when_goal_live_per_100_turns: Some(0.5),
                    scoring_turn_rate: Some(scoring_rate),
                })
                .collect()
        };

        let mut base = RulesetConfig::canonical();
        base.match_points = 3;
        base.mismatch_points = 0;
        base.dead_end_penalty = -1;
        base.void_points = -1;
        base.void_behavior = VoidBehavior::OptionalSwap;
        base.turn_order_mode = TurnOrderMode::PlayThenMove;

        let mut with_sanc = base.clone();
        with_sanc.know_how_mode = KnowHowMode::Sanctuary;

        let mut with_hijack = base.clone();
        with_hijack.command_mode = CommandMode::HijackScore;
        with_hijack.command_steps = 3;

        let mut with_opt = base.clone();
        with_opt.optional_power = true;

        let sl_low = mk_slices(0.38);
        let sl_high = mk_slices(0.58);

        let r_base_low = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "base-low",
                label: "base-low",
                ruleset: &base,
                slices: &sl_low,
            },
            &deck,
        );
        let r_base_high = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "base-high",
                label: "base-high",
                ruleset: &base,
                slices: &sl_high,
            },
            &deck,
        );
        let r_sanc = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "sanc",
                label: "sanc",
                ruleset: &with_sanc,
                slices: &sl_low,
            },
            &deck,
        );
        let r_hijack = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "hijack",
                label: "hijack",
                ruleset: &with_hijack,
                slices: &sl_low,
            },
            &deck,
        );
        let r_opt = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "opt",
                label: "opt",
                ruleset: &with_opt,
                slices: &sl_low,
            },
            &deck,
        );

        // 1. Cutting dead turns (38% -> 58% scoring turns) meaningfully lifts BGG coalition
        assert!(
            r_base_high.coalition > r_base_low.coalition + 0.025,
            "higher scoring_turn_rate should lift BGG: high={} vs low={}",
            r_base_high.coalition,
            r_base_low.coalition
        );
        // 2. Sanctuary hardcoded flag bonus is now modest (< 0.04 BGG instead of old +0.097 distortion)
        assert!(
            (r_sanc.coalition - r_base_low.coalition).abs() < 0.04,
            "Sanctuary hardcoded BGG distortion too large: {} vs {}",
            r_sanc.coalition,
            r_base_low.coalition
        );
        // 3. Hijack Command has strictly lower prospect-loss-aversion than Canon5
        assert!(
            r_hijack.loss_aversion < r_base_low.loss_aversion,
            "Hijack should lower loss aversion: {} vs {}",
            r_hijack.loss_aversion,
            r_base_low.loss_aversion
        );
        // 4. Optional powers reduce teach time
        assert!(
            r_opt.teach_min < r_base_low.teach_min,
            "optional_power should lower teach time: {} vs {}",
            r_opt.teach_min,
            r_base_low.teach_min
        );

        // 5. Wave 3: 100% label invariance (display label / permutation_id never leak into scores!)
        let r_short = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "a",
                label: "a",
                ruleset: &base,
                slices: &sl_high,
            },
            &deck,
        );
        let r_long = evaluate_single_permutation(
            &AudienceInput {
                permutation_id: "very-long-descriptive-id-with-keywords-clunky-brilliant-chaos",
                label: "Enthusiastic Standout Hit vs Terrible Clunky Bounce 999",
                ruleset: &base,
                slices: &sl_high,
            },
            &deck,
        );
        assert!(
            (r_short.coalition - r_long.coalition).abs() < 1e-12,
            "audience scoring must be 100% label-invariant: {} vs {}",
            r_short.coalition,
            r_long.coalition
        );
    }
}
