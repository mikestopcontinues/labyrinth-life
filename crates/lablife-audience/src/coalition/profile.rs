use super::{
    BggPlayerCountPollRow, DeductionAndTeachDiagnostics, GameDesignProfile,
    PlayerCountTelemetrySlice, round4,
};
use lablife_core::{
    BoardTopology, CommandMode, DefenseSlot, FreshHexMode, GoalSwapMode, HazardMoveMode,
    RulesetSpec,
};

fn compute_playmat_profile(ruleset: &RulesetSpec) -> &'static str {
    match ruleset.board {
        BoardTopology::Open => "open_table",
        BoardTopology::Playmat18 => "pm18_forgiving",
    }
}

pub fn compute_deduction_and_teach_diagnostics(
    ruleset: &RulesetSpec,
    slices: &[PlayerCountTelemetrySlice],
) -> DeductionAndTeachDiagnostics {
    // Baked v13 constants: physical-only hazards (0 / -1 / -1), allow_negative_scores=false,
    // turn_order=choice, power_use=optional, all 16 powers active, no sabotage cooldown.
    let negative_deduction_channels = 2usize;
    let deduction_magnitude_sum = 2i32;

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

    let involuntary_push_amplifier = match ruleset.command {
        CommandMode::Canon5 | CommandMode::Canon3 => 1.22,
        CommandMode::Hijack3 => 1.0,
    };
    let weighted_channel_severity = 0.08 + 0.07;
    let raw_loss_sting = 2.25
        * involuntary_push_amplifier
        * mean_sting_rate
        * weighted_channel_severity
        * (0.65 + mean_hazards_per_game / 8.0).clamp(0.65, 1.6);

    let hazard_move_teach_tax = match ruleset.hazard_move {
        HazardMoveMode::Ricochet => 0.35,
        HazardMoveMode::Stop => 0.0,
    };
    // Uniform 0.14 Sanctuary teach tax across Know-How, Luck, and Philosophy slots.
    let sanctuary_teach_tax = if ruleset.defense.sanctuary_scope().is_some() {
        0.14
    } else {
        0.0
    };
    let command_teach_tax = match ruleset.command {
        CommandMode::Hijack3 => 0.18,
        CommandMode::Canon5 | CommandMode::Canon3 => 0.0,
    };
    let fresh_hex_teach_tax = match ruleset.fresh_hex {
        FreshHexMode::Off => 0.0,
        FreshHexMode::OncePerTurn => 0.12,
    };
    // draw1-pick-hand and keep-goal-hand stay neutral vs blind-top on fixed telemetry.
    let goal_swap_teach_tax = match ruleset.goal_swap {
        GoalSwapMode::BlindTop | GoalSwapMode::Draw1PickHand | GoalSwapMode::KeepGoalHand => 0.0,
        GoalSwapMode::Draw2Pick1 => 0.15,
    };
    let estimated_teach_minutes = round4(
        (3.2_f64 + 0.09 * 16.0
            + 0.45 // turn_order=choice
            + hazard_move_teach_tax
            + sanctuary_teach_tax
            + command_teach_tax
            - 0.15 // power_use=optional
            + fresh_hex_teach_tax
            + goal_swap_teach_tax)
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

    DeductionAndTeachDiagnostics {
        negative_deduction_channels,
        deduction_magnitude_sum,
        prospect_loss_aversion_penalty: round4(raw_loss_sting.clamp(0.0, 0.85)),
        estimated_teach_minutes,
        mean_dead_end_dodge_rate_per_100_turns: mean_dodge,
        mean_live_goal_void_rate_per_100_turns: mean_live_void,
        exploit_gameyness_penalty,
        low_stakes_flatness_penalty: 0.0,
        playmat_profile: compute_playmat_profile(ruleset),
    }
}

pub fn translate_telemetry_to_design_profile(
    permutation_id: &str,
    label: &str,
    ruleset: &RulesetSpec,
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

    // Baked v13 constants: turn_order=choice (43.0s/turn), Luck=Sanctuary removes TrimHand (-1.2s/t).
    let seconds_per_turn = 43.0
        - if matches!(ruleset.defense, DefenseSlot::Luck { .. }) {
            1.2
        } else {
            0.0
        };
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

    let has_sanctuary = ruleset.defense.sanctuary_scope().is_some();

    let weight = (1.5
        + 0.025 * 16.0
        + 0.14 // turn_order=choice
        + 0.045 * (diag.negative_deduction_channels as f64)
        + 0.03 * (diag.estimated_teach_minutes - 5.4).max(0.0))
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
        0.59 + if has_sanctuary { 0.02 } else { 0.0 }
    };

    let base_playmat_spatial = match diag.playmat_profile {
        "open_table" => 0.94,
        _ => 0.9,
    };
    let fresh_hex_spatial_bonus = match ruleset.fresh_hex {
        FreshHexMode::OncePerTurn => 0.015,
        FreshHexMode::Off => 0.0,
    };
    let playmat_spatial_score = (base_playmat_spatial + fresh_hex_spatial_bonus
        - 0.34 * diag.exploit_gameyness_penalty)
        .clamp(0.45, 0.96);

    let fresh_hex_agency_bonus = match ruleset.fresh_hex {
        FreshHexMode::Off => 0.0,
        FreshHexMode::OncePerTurn => 0.02,
    };
    let goal_swap_agency_bonus = match ruleset.goal_swap {
        GoalSwapMode::BlindTop | GoalSwapMode::Draw1PickHand | GoalSwapMode::KeepGoalHand => 0.0,
        GoalSwapMode::Draw2Pick1 => 0.03,
    };

    // Baked v13 constants: turn_order=choice (+0.02), power_use=optional (+0.02).
    let agency_control = (0.42
        + 0.38 * empirical_skill
        + 0.04
        + if has_sanctuary { 0.02 } else { 0.0 }
        + fresh_hex_agency_bonus
        + goal_swap_agency_bonus
        - 0.18 * dead_turn_excess
        - 0.35 * mean_sd
        - 0.25 * mean_fizzle
        - 0.16 * diag.prospect_loss_aversion_penalty
        - 0.36 * diag.exploit_gameyness_penalty)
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
        + 0.15 * dead_turn_excess)
        .clamp(0.02, 0.95);

    let command_sharpness = match ruleset.command {
        CommandMode::Hijack3 => 0.22,
        CommandMode::Canon5 | CommandMode::Canon3 => 0.28,
    };
    let theft_sharpness = 0.28;
    let direct_conflict_teeth = (0.24f64 + command_sharpness + theft_sharpness).clamp(0.1, 0.95);
    let peaceful_cozy_signal = 0.08_f64;

    let command_chaos_tax = match ruleset.command {
        CommandMode::Hijack3 => 0.015,
        CommandMode::Canon5 | CommandMode::Canon3 => {
            0.02 * f64::from(ruleset.command_steps().saturating_sub(2))
        }
    };
    let goal_swap_chaos_delta = match ruleset.goal_swap {
        GoalSwapMode::BlindTop | GoalSwapMode::Draw1PickHand | GoalSwapMode::KeepGoalHand => 0.0,
        GoalSwapMode::Draw2Pick1 => -0.015,
    };

    let arbitrary_chaos_risk = (0.08
        + 0.32 * mean_sd
        + 0.22 * diag.prospect_loss_aversion_penalty
        + 0.32 * diag.exploit_gameyness_penalty
        + if has_sanctuary { 0.0 } else { 0.012 }
        + command_chaos_tax
        + goal_swap_chaos_delta)
        .clamp(0.03, 0.85);
    GameDesignProfile {
        id: permutation_id.to_owned(),
        name: label.to_owned(),
        weight: round4(weight),
        play_time_minutes,
        play_time_minutes_exact,
        true_sweet_spot_max_players: sweet_max,
        brisk_pacing: round4(brisk_pacing),
        living_spatial_map: round4(playmat_spatial_score),
        multi_use_card_combo: round4((0.72_f64 + 0.012 * 16.0).clamp(0.4, 0.95)),
        direct_conflict_teeth: round4(direct_conflict_teeth),
        peaceful_cozy_signal,
        agency_control: round4(agency_control),
        arbitrary_chaos_risk: round4(arbitrary_chaos_risk),
        stall_ap_lockout_risk: round4(stall_ap_lockout_risk),
        craft_visual_presence: 0.9,
        ergonomic_legibility: 0.91,
        flimsy_micro_filler_signal: 0.0,
        sterile_nameless_abstract: 0.0,
        character_satire_warmth: 0.84,
        fomo_withheld_risk: 0.0,
        honest_expectation_framing: 0.94,
    }
}
