use super::{
    BggPlayerCountPollRow, DeductionAndTeachDiagnostics, GameDesignProfile,
    PlayerCountTelemetrySlice, round4,
};
use lablife_core::{
    BoardModifyScope, CommandMode, DevianceMode, FreshHexMode, GoalSwapMode, HazardMoveMode,
    KnowHowMode, LuckMode, PlaymatRimMode, Power, RulesetConfig, TurnOrderMode, VoidBehavior,
};

fn compute_playmat_profile(ruleset: &RulesetConfig) -> &'static str {
    if !ruleset.infinite_playmat {
        return "open_table";
    }
    match ruleset.playmat_rim_mode {
        PlaymatRimMode::Full18Loops => "pm18_forgiving",
        PlaymatRimMode::Half9Loops => "pm9_balanced",
        PlaymatRimMode::SixLoops => "pm6_taut",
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
                    ((s.dead_ends_per_game + s.voids_per_game) / s.avg_turns.max(10.0))
                        .clamp(0.0, 0.45)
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
    let involuntary_push_amplifier = if ruleset.command_mode == CommandMode::Canonical {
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
        * (0.65 + mean_hazards_per_game / 8.0).clamp(0.65, 1.6);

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
        LuckMode::Sanctuary => 0.14,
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
            + 0.16 * ((negative_deduction_channels as f64) - 2.0).max(0.0)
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
    let wall_dodge_term = 0.16 * (mean_dodge / 1.1).clamp(0.0, 1.6);
    let live_void_exploit_term = 0.22 * (excess_live_void / 1.0).clamp(0.0, 1.6);
    let exploit_gameyness_penalty =
        round4((wall_dodge_term + live_void_exploit_term).clamp(0.0, 0.45));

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
        prospect_loss_aversion_penalty: round4(raw_loss_sting.clamp(0.0, 0.85)),
        estimated_teach_minutes,
        mean_dead_end_dodge_rate_per_100_turns: mean_dodge,
        mean_live_goal_void_rate_per_100_turns: mean_live_void,
        exploit_gameyness_penalty,
        low_stakes_flatness_penalty,
        playmat_profile: compute_playmat_profile(ruleset),
    }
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
    let play_time_minutes_exact = ((weighted_turns * seconds_per_turn) / 60.0).clamp(12.0, 120.0);
    let play_time_minutes = play_time_minutes_exact.round() as i32;
    let brisk_pacing =
        (1.0 - (play_time_minutes_exact - 24.0).max(0.0) / 65.0 - 0.22 * dead_turn_excess)
            .clamp(0.0, 1.0);

    let disabled_cnt = ruleset.disabled_powers_mask.count_ones() as usize;
    let active_power_count = 16usize.saturating_sub(disabled_cnt).max(4) as f64;
    let has_sanctuary = ruleset.know_how_mode == KnowHowMode::Sanctuary
        || ruleset.deviance_mode == DevianceMode::Sanctuary
        || ruleset.luck_mode == LuckMode::Sanctuary;

    let weight = (1.5
        + 0.025 * active_power_count
        + if is_choice_turn { 0.14 } else { 0.0 }
        + 0.045 * (diag.negative_deduction_channels as f64)
        + 0.03 * (diag.estimated_teach_minutes - 5.4).max(0.0)
        + if ruleset.infinite_playmat { 0.03 } else { 0.0 })
    .clamp(1.2, 3.2);

    let mut skill_sum = 0.0;
    let mut skill_cnt = 0usize;
    for s in slice_ref {
        if let Some(wr) = s.skill_win_rate {
            let baseline = 1.0 / (s.player_count.max(2) as f64);
            skill_sum += ((wr - baseline) / (1.0 - baseline)).clamp(0.0, 1.0);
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
        LuckMode::DiscardAndDraw | LuckMode::Sanctuary => 0.0,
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
    let playmat_spatial_score = (base_playmat_spatial
        + fresh_hex_spatial_bonus
        - 0.34 * diag.exploit_gameyness_penalty
        - 0.42 * diag.low_stakes_flatness_penalty)
        .clamp(0.45, 0.96);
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

    let agency_control = (0.42
        + 0.38 * empirical_skill
        + if is_choice_turn { 0.02 } else { 0.0 }
        + if has_sanctuary { 0.02 } else { 0.0 }
        + if ruleset.optional_power { 0.02 } else { 0.0 }
        + fresh_hex_agency_bonus
        + goal_swap_agency_bonus
        + luck_filter_bonus
        + full_ricochet_blind_void_penalty
        + zero_point_wall_bounce_softness
        - 0.18 * dead_turn_excess
        - 0.35 * mean_sd
        - 0.25 * mean_fizzle
        - 0.16 * diag.prospect_loss_aversion_penalty
        - 0.36 * diag.exploit_gameyness_penalty
        - 0.38 * diag.low_stakes_flatness_penalty)
        .clamp(0.1, 0.98);

    let mut sweet_max = 2usize;
    let mut sweet_max_cont = 2.0f64;
    for row in poll {
        if row.verdict == "best" || row.verdict == "recommended" {
            sweet_max = sweet_max.max(row.p);
        }
        let app = row.best + row.rec;
        let frac = ((app - 58.0) / 10.0).clamp(0.0, 1.0);
        if frac > 0.0 {
            let eff_p = 2.0 + ((row.p.saturating_sub(2)) as f64) * frac;
            sweet_max_cont = sweet_max_cont.max(eff_p);
        }
    }

    let excess_live_void_ratio =
        (diag.mean_live_goal_void_rate_per_100_turns - 0.58).clamp(0.0, 1.6);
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

    let stall_ap_lockout_risk = (0.04
        + 0.55 * mean_dl
        + 0.38 * mean_sd
        + 0.28 * ((mean_turns - 38.0) / 26.0).clamp(0.0, 1.0)
        + 0.32 * diag.prospect_loss_aversion_penalty
        + 0.05
            * f64::from((diag.deduction_magnitude_sum - 1).max(0))
            * (mean_hazards / 6.0).clamp(0.0, 1.0)
        + 0.07 * (5.0 - sweet_max_cont).max(0.0)
        + 0.14 * excess_live_void_ratio
        + 0.15 * dead_turn_excess
        + goal_swap_ap_tax
        + unprinted_hesitation_tax)
        .clamp(0.02, 0.95);

    let is_disabled = |p: Power| (ruleset.disabled_powers_mask & (1u16 << p.index())) != 0;
    let command_sharpness = if is_disabled(Power::Command) {
        0.0
    } else if ruleset.command_mode == CommandMode::PositionalOnly {
        0.14
    } else if ruleset.command_mode == CommandMode::HijackScore {
        0.22
    } else {
        0.28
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
    let direct_conflict_teeth = ((0.24f64 + command_sharpness + theft_sharpness)
        * scope_factor
        * cooldown_damping
        * wall_trap_teeth)
        .clamp(0.1, 0.95);
    let peaceful_cozy_signal =
        round4((0.08 + 1.55 * diag.low_stakes_flatness_penalty).clamp(0.08, 0.72));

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
    } else if ruleset.command_mode == CommandMode::Canonical {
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

    let arbitrary_chaos_risk = (0.08
        + 0.32 * mean_sd
        + 0.22 * diag.prospect_loss_aversion_penalty
        + 0.32 * diag.exploit_gameyness_penalty
        + if has_sanctuary { 0.0 } else { 0.02 }
        + command_chaos_tax
        + top_deck_chaos_tax
        + goal_swap_chaos_delta
        + full_ricochet_chaos_tax
        - luck_filter_bonus)
        .clamp(0.03, 0.85);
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
        multi_use_card_combo: round4(
            (0.72 + 0.012 * active_power_count + luck_combo_bonus).clamp(0.4, 0.95),
        ),
        direct_conflict_teeth: round4(direct_conflict_teeth),
        peaceful_cozy_signal,
        agency_control: round4(agency_control),
        arbitrary_chaos_risk: round4(arbitrary_chaos_risk),
        stall_ap_lockout_risk: round4(stall_ap_lockout_risk),
        craft_visual_presence: round4((0.9f64 + playmat_table_bonus).clamp(0.0, 0.98)),
        ergonomic_legibility: round4(
            (0.91f64 + playmat_table_bonus * 0.5 - unprinted_legibility_tax).clamp(0.0, 0.98),
        ),
        flimsy_micro_filler_signal: 0.0,
        sterile_nameless_abstract: 0.0,
        character_satire_warmth: 0.84,
        fomo_withheld_risk: 0.0,
        honest_expectation_framing: 0.94,
    }
}
