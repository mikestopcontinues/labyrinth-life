use super::specs::{ExecutionDiagnostics, MATURE_STANDALONE_MIN_AGE, MATURE_STANDALONE_YEAR};
use super::wave_features::compute_wave_cqr_deltas;
use super::{CqrAudienceSummaryInput, CqrTelemetryInput, js_round, round4};
use crate::axes::{RulesetAxes, resolve_effective_know_how, resolve_hazard_channels};
use crate::error::{AudienceError, AudienceResult};
use std::collections::HashSet;

const STANDALONE_GRAPH_AND_TIME_6: [f64; 6] = [0.0, 0.0, 0.0, 0.45, 0.12, 0.25];
const NEUTRAL_DEBUT_CREATOR_HALO_3: [f64; 3] = [0.0, 0.0, 0.0];

pub fn project_ruleset_internal(
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
) -> AudienceResult<([f64; 76], HashSet<&'static str>, ExecutionDiagnostics)> {
    let (is_choice, base_sec_4p, turn_agency, turn_teach, turn_crisp) =
        match axes.turn_order.as_str() {
            "choice" => (true, 43.0, 0.02, 0.45, 0.06),
            "play-then-move" => (false, 36.0, 0.005, 0.05, 0.0),
            "move-first" => (false, 35.0, 0.0, 0.0, -0.05),
            other => {
                return Err(AudienceError::InvalidAxisValue {
                    axis: "turn_order",
                    value: other.to_owned(),
                });
            }
        };

    let move_steps_str = if axes.move_steps.is_empty() {
        "5"
    } else {
        axes.move_steps.as_str()
    };
    let (steps_sec, steps_spatial, steps_chaos) = match move_steps_str {
        "5" => (0.0, 0.0, 0.0),
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "move_steps",
                value: other.to_owned(),
            });
        }
    };

    let power_use_str = if axes.power_use.is_empty() {
        "mandatory"
    } else {
        axes.power_use.as_str()
    };
    let (power_agency, power_teach, power_fizzle_relief) = match power_use_str {
        "mandatory" => (0.0, 0.0, 0.0),
        "optional" => (0.02, -0.15, 0.015),
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "power_use",
                value: other.to_owned(),
            });
        }
    };

    let fresh_hex_str = if axes.fresh_hex.is_empty() {
        "off"
    } else {
        axes.fresh_hex.as_str()
    };
    let (fresh_spatial, fresh_agency, fresh_teach, fresh_clutter) = match fresh_hex_str {
        "off" => (0.0, 0.0, 0.0, 0.0),
        "once-per-turn" => (0.018, 0.022, 0.1, 0.0),
        "exclude-turn-start" => (0.008, 0.006, 0.24, 0.028),
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "fresh_hex",
                value: other.to_owned(),
            });
        }
    };

    let goal_swap_str = if axes.goal_swap.is_empty() {
        "blind-top"
    } else {
        axes.goal_swap.as_str()
    };
    let (swap_agency, swap_chaos, swap_ap_tax, swap_legib_tax, swap_teach) =
        match axes.void_rule.as_str() {
            "auto-replace" => (0.0, 0.0, 0.0, 0.0, 0.0),
            "optional-swap" => match goal_swap_str {
                "blind-top" => (0.0, 0.0, 0.0, 0.0, 0.12),
                "draw2-pick1" => (0.032, -0.022, 0.0, 0.0, 0.22),
                "crossroads3" => (0.024, -0.016, 0.045, 0.042, 0.38),
                other => {
                    return Err(AudienceError::InvalidAxisValue {
                        axis: "goal_swap",
                        value: other.to_owned(),
                    });
                }
            },
            other => {
                return Err(AudienceError::InvalidAxisValue {
                    axis: "void_rule",
                    value: other.to_owned(),
                });
            }
        };

    let (cmd_sharpness, cmd_active_chaos, cmd_crowd_factor, cmd_teach) =
        match axes.command.as_str() {
            "canon5" => (0.28, 0.07, 1.28, 0.0),
            "canon3" => (0.25, 0.025, 1.12, 0.0),
            "pos5" => (0.15, 0.02, 1.05, 0.08),
            "pos3" => (0.13, 0.0, 0.96, 0.08),
            "hijack3" => (0.21, 0.012, 1.06, 0.18),
            other => {
                return Err(AudienceError::InvalidAxisValue {
                    axis: "command",
                    value: other.to_owned(),
                });
            }
        };

    let (luck_filter, luck_chaos, luck_teach) = match axes.luck.as_str() {
        "replace-hand" | "sanctuary" => (0.0, 0.0, 0.0),
        "draw2-keep3" => (0.05, 0.0, 0.0),
        "draw3-keep3" => (0.052, 0.0, 0.0),
        "top-deck-power" => (0.02, 0.025, 0.1),
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "luck",
                value: other.to_owned(),
            });
        }
    };

    let deck_str = match axes.deck_exhaustion.as_str() {
        "" | "reshuffle" | "reshuffle-sd" => "reshuffle",
        other => other,
    };
    let (deck_chaos, deck_teach) = match deck_str {
        "reshuffle" => (0.0, 0.0),
        "no-reshuffle-sd" | "sudden-death-only" => (0.025, 0.14),
        "no-reshuffle-draw" => (0.018, 0.12),
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "deck_exhaustion",
                value: other.to_owned(),
            });
        }
    };

    let (infinite_playmat, board_spatial, board_table_bonus, board_teach) =
        match axes.board.as_str() {
            "open" => (false, 0.94, 0.0, 0.0),
            "pm18" => (true, 0.91, 0.03, 0.1),
            "pm9" => (true, 0.93, 0.03, 0.12),
            other => {
                return Err(AudienceError::InvalidAxisValue {
                    axis: "board",
                    value: other.to_owned(),
                });
            }
        };

    let (neg_mismatch, neg_dead_end, neg_void) = resolve_hazard_channels(&axes.hazards)?;
    let wave = compute_wave_cqr_deltas(axes)?;
    let neg_channels = f64::from(neg_mismatch + neg_dead_end + neg_void);
    let deduction_mag_sum = neg_channels;
    let has_sanctuary = axes.sanctuary_slot != "none";
    let know_how_mode =
        resolve_effective_know_how(&axes.sanctuary_slot, &axes.know_how_override)?;

    let (hm_blind_void, hm_soft_wall, hm_legib_tax, hm_teach) = match axes.hazard_move.as_str() {
        "stop" => (0.0, 0.0, 0.0, 0.0),
        "ricochet" => (
            if neg_void > 0 || axes.void_rule != "auto-replace" {
                -0.018
            } else {
                -0.01
            },
            if neg_dead_end == 0 { -0.025 } else { 0.0 },
            0.008,
            0.14,
        ),
        "ricochet-walls-stop-void" => (
            0.0,
            if neg_dead_end == 0 { -0.025 } else { 0.0 },
            0.014,
            0.22,
        ),
        other => {
            return Err(AudienceError::InvalidAxisValue {
                axis: "hazard_move",
                value: other.to_owned(),
            });
        }
    };

    let sd_frac = (ai.sd_pct / 100.0).clamp(0.0, 1.0);
    let mean_sd = 0.9 * sd_frac;
    let mean_dl = 0.1 * sd_frac;
    let mean_fizzle =
        (0.1 - 0.075 * (ai.fairness.clamp(0.0, 100.0) / 100.0) - power_fizzle_relief)
            .clamp(0.012, 0.14);
    let empirical_skill = (0.16 + 0.62 * (ai.skill.clamp(0.0, 100.0) / 100.0)).clamp(0.08, 0.88);
    let loss_frac = (ai.loss_pct / 100.0).clamp(0.0, 1.0);
    let mean_hazards = (loss_frac * ai.turns.max(8.0)).max(0.4);
    let dead_turn_excess = match ai.scoring_rate {
        Some(sr) => (0.55 - sr).clamp(0.0, 0.35),
        None => ((90.0 - ai.pacing.clamp(30.0, 100.0)) / 180.0).clamp(0.0, 0.25),
    };

    let sec_per_turn_4p: f64 =
        base_sec_4p + steps_sec + wave.sec_4p + if infinite_playmat { -2.0 } else { 0.0 };
    let est_turns_4p = (ai.turns * 0.93).clamp(10.0, 160.0);
    let play_time_minutes = js_round(((est_turns_4p * sec_per_turn_4p) / 60.0).clamp(10.0, 120.0));
    let brisk_pacing = round4(
        (1.0 - (play_time_minutes - 22.0).max(0.0) / 68.0 - 0.22 * dead_turn_excess)
            .clamp(0.0, 1.0),
    );

    // Canonical 1-5P + 8 Bold-Hue Minis box framing:
    // - Loop strictly over supported multiplayer seats 2..=5 (fixes hardcoded 6P downtime leak!).
    // - Anchor 1P seat curve empirically from Wave-5.5 crowned solo champions (best=0.34, notRec=0.11).
    let max_box_players = 5usize;
    let mut best_share_by_seat = [0.0f64; 7];
    let mut not_rec_by_seat = [0.0f64; 7];
    best_share_by_seat[1] = 0.34;
    not_rec_by_seat[1] = 0.11;
    let mut sum_24 = 0.0;
    let mut sum_56 = 0.0;
    let mut cnt_56 = 0usize;
    let mut sweet_max = 2usize;
    for p_count in 2usize..=max_box_players {
        let turns_scale = match p_count {
            2 => {
                if wave.is_twin_2p {
                    0.98
                } else {
                    0.84
                }
            }
            3 => 0.93,
            4 => 1.0,
            5 => 1.06,
            _ => 1.15,
        };
        let seat_turns = (est_turns_4p * turns_scale).max(8.0);
        let seat_sec_per_turn = sec_per_turn_4p * 0.72 + (p_count.saturating_sub(3) as f64) * 2.1;
        let seat_min = (seat_turns * seat_sec_per_turn * 1.18) / 60.0;
        let wait_sec = ((p_count - 1) as f64) * seat_sec_per_turn;
        let downtime_pen = ((wait_sec - 120.0) / 110.0).clamp(0.0, 1.0);
        let duration_pen = ((seat_min - 45.0) / 40.0).clamp(0.0, 1.0);
        let sd_pen = (1.85 * sd_frac).clamp(0.0, 1.0);
        let two_p_solitaire = if p_count == 2 {
            (if wave.is_twin_2p { 0.02f64 } else { 0.10f64 } - 0.35 * fresh_spatial).max(0.0)
        } else {
            0.0
        };
        let crowd_chaos = if p_count >= 5 {
            0.115 * ((p_count - 4) as f64) * cmd_crowd_factor
                + steps_chaos * ((p_count - 4) as f64)
        } else {
            0.0
        };
        let quality = (0.78 + 0.22 * empirical_skill
            - 0.34 * downtime_pen
            - 0.24 * duration_pen
            - 0.48 * sd_pen
            - two_p_solitaire
            - crowd_chaos
            - 0.35 * (swap_ap_tax + wave.ap_tax))
            .clamp(0.04, 0.96);
        let not_rec_pct = ((1.0 - quality) * 100.0 * 0.92).clamp(2.0, 92.0);
        let remaining = 100.0 - not_rec_pct;
        let best_ratio = ((quality - 0.42)
            * 1.35
            * if p_count == 3 || p_count == 4 {
                1.12
            } else {
                0.85
            })
        .clamp(0.05, 0.76);
        let best_pct = remaining * best_ratio;
        let rec_pct = (100.0 - not_rec_pct - best_pct).max(0.0);
        if best_pct + rec_pct >= 68.0 {
            sweet_max = sweet_max.max(p_count);
        }
        let seat_approval = ((best_pct + 0.8 * rec_pct) / 100.0).clamp(0.0, 1.0);
        if p_count <= 4 {
            sum_24 += seat_approval;
        } else {
            sum_56 += seat_approval;
            cnt_56 += 1;
        }
        best_share_by_seat[p_count] = best_pct / 100.0;
        not_rec_by_seat[p_count] = not_rec_pct / 100.0;
    }

    let approval_2to4 = round4(sum_24 / 3.0);
    let approval_5to6 = round4(sum_56 / (cnt_56.max(1) as f64));
    let scale_overclaim =
        round4(((max_box_players.saturating_sub(sweet_max) as f64) / 4.0).clamp(0.0, 1.0));

    let mut seat_curve_18 = [0.0f64; 18];
    for n in 1usize..=6usize {
        let is_sup = usize::from((1..=max_box_players).contains(&n));
        seat_curve_18[n - 1] = is_sup as f64;
        if is_sup == 1 {
            seat_curve_18[6 + n - 1] = round4(best_share_by_seat[n].clamp(0.0, 1.0));
            seat_curve_18[12 + n - 1] =
                round4((not_rec_by_seat[n].clamp(0.0, 1.0) - 0.15).max(0.0));
        }
    }

    let excess_live_void_per_100t = (ai.vl - 0.58).max(0.0);
    let wall_dodge_term = 0.16 * (ai.ded / 1.1).clamp(0.0, 1.6);
    let live_void_exploit_term = 0.22 * (excess_live_void_per_100t / 1.0).clamp(0.0, 1.6);
    let scaled_exploit_penalty = (wall_dodge_term + live_void_exploit_term).clamp(0.0, 0.45);

    let scaled_flatness_penalty = if neg_dead_end == 0 && neg_mismatch == 0 && neg_void == 0 {
        0.36
    } else if neg_dead_end == 0 && neg_mismatch == 0 {
        0.25
    } else if neg_dead_end == 0 {
        0.12
    } else if neg_void == 0 && neg_mismatch == 0 {
        0.03
    } else {
        0.0
    };

    let derived_loss_penalty =
        (0.45 * loss_frac + 0.65 * audience.loss_aversion.clamp(0.0, 1.0)).clamp(0.0, 0.95);

    let computed_teach_min = (4.64
        + turn_teach
        + board_teach
        + hm_teach
        + if know_how_mode == "remove-and-draw" {
            0.28
        } else {
            0.0
        }
        + match axes.sanctuary_slot.as_str() {
            "know-how" => 0.18,
            "deviance" | "luck" => 0.14,
            _ => 0.0,
        }
        + cmd_teach
        + luck_teach
        + power_teach
        + fresh_teach
        + swap_teach
        + deck_teach
        + wave.teach_min
        + 0.16 * (neg_channels - 2.0).max(0.0))
    .max(2.5);
    let teach_extra = (computed_teach_min - 4.64).max(0.0);

    let excess_live_void_ratio = (excess_live_void_per_100t / 1.0).clamp(0.0, 1.8);
    let unprinted_legib_tax = if know_how_mode == "remove-and-draw" {
        0.032
    } else {
        0.0
    } + hm_legib_tax
        + fresh_clutter
        + swap_legib_tax
        + wave.legib_tax;
    let unprinted_hesit_tax = if know_how_mode == "remove-and-draw" {
        0.016
    } else {
        0.0
    } + if neg_channels >= 3.0 { 0.024 } else { 0.0 }
        + 0.6 * fresh_clutter;

    let weight = round4(
        (1.5 + 0.025 * 16.0
            + if is_choice { 0.11 } else { 0.0 }
            + if has_sanctuary { 0.03 } else { 0.0 }
            + 0.025 * neg_channels.min(2.0)
            + if infinite_playmat { 0.02 } else { 0.0 }
            + 0.08 * teach_extra
            + 0.35 * unprinted_legib_tax)
            .clamp(1.2, 3.2),
    );

    let living_spatial_map = round4(
        (board_spatial + fresh_spatial + steps_spatial
            - 0.34 * scaled_exploit_penalty
            - 0.42 * scaled_flatness_penalty)
            .clamp(0.35, 0.96),
    );

    let agency_control = round4(
        (0.42 + 0.38 * empirical_skill
            + turn_agency
            + if has_sanctuary { 0.02 } else { 0.0 }
            + power_agency
            + fresh_agency
            + swap_agency
            + wave.agency
            + luck_filter
            + hm_blind_void
            + hm_soft_wall
            - 0.18 * dead_turn_excess
            - 0.35 * mean_sd
            - 0.25 * mean_fizzle
            - 0.16 * derived_loss_penalty
            - 0.36 * scaled_exploit_penalty
            - 0.38 * scaled_flatness_penalty)
            .clamp(0.08, 0.98),
    );

    let stall_ap_lockout_risk = round4(
        (0.04 + 0.55 * mean_dl
            + 0.38 * mean_sd
            + 0.28 * ((est_turns_4p + steps_sec * 0.8 - 36.0) / 28.0).clamp(0.0, 1.0)
            + 0.32 * derived_loss_penalty
            + 0.05 * (deduction_mag_sum - 1.0).max(0.0) * (mean_hazards / 6.0).clamp(0.0, 1.0)
            + 0.07 * (5usize.saturating_sub(sweet_max) as f64)
            + 0.14 * excess_live_void_ratio
            + swap_ap_tax
            + wave.ap_tax
            + unprinted_hesit_tax)
            .clamp(0.02, 0.95),
    );

    let theft_sharpness = 0.2 + if axes.sanctuary_slot == "deviance" {
        0.0
    } else {
        0.08
    };
    let wall_trap_teeth_factor = if scaled_flatness_penalty >= 0.3 {
        0.56
    } else if scaled_flatness_penalty >= 0.2 {
        0.68
    } else if scaled_flatness_penalty >= 0.1 {
        0.86
    } else {
        1.0
    };
    let direct_conflict_teeth = round4(
        ((0.24f64 + cmd_sharpness + theft_sharpness) * wall_trap_teeth_factor).clamp(0.08, 0.95),
    );
    let peaceful_cozy_signal = round4((0.08 + 1.55 * scaled_flatness_penalty).clamp(0.08, 0.72));

    let arbitrary_chaos_risk = round4(
        (0.08 + 0.32 * mean_sd
            + 0.22 * derived_loss_penalty
            + 0.32 * scaled_exploit_penalty
            + if has_sanctuary { 0.0 } else { 0.025 }
            + cmd_active_chaos
            + luck_chaos
            + deck_chaos
            + steps_chaos
            + swap_chaos
            + wave.chaos
            - luck_filter)
            .clamp(0.03, 0.88),
    );

    let core_loop_health = (0.45 * agency_control
        + 0.25 * brisk_pacing
        + 0.3 * living_spatial_map
        - 0.35 * stall_ap_lockout_risk
        - 0.28 * arbitrary_chaos_risk)
        .clamp(0.0, 1.0);
    let craft_loop_coupling_alpha = 0.5;
    let coupling_multiplier = 1.0
        - craft_loop_coupling_alpha * (1.0 - (0.35 + 0.72 * core_loop_health).clamp(0.35, 1.05));
    let effective_craft = ((0.9 + board_table_bonus) * coupling_multiplier).clamp(0.15, 0.98);
    let aligned_craft = round4((0.12 + 0.84 * effective_craft).clamp(0.12, 0.92));
    let character_satire_warmth =
        round4((0.84 * (0.5 + 0.5 * coupling_multiplier)).clamp(0.15, 0.96));
    let multi_use_card_combo = round4((0.72f64 + 0.012 * 16.0).clamp(0.4, 0.95));

    let curated_light_tactical_spark = round4(
        (brisk_pacing
            * (0.32 * multi_use_card_combo
                + 0.26 * agency_control
                + 0.22 * aligned_craft
                + 0.16 * character_satire_warmth))
            .clamp(0.0, 1.0),
    );
    let ergonomic_legibility =
        round4((0.91 + board_table_bonus * 0.5 - unprinted_legib_tax).clamp(0.2, 0.98));

    let rule_clutter_incidence = round4(
        (0.03 + 0.11 * teach_extra
            + 2.1 * unprinted_legib_tax
            + if neg_channels >= 3.0 { 0.14 } else { 0.0 })
            .clamp(0.0, 1.0),
    );
    let flat_toothless_incidence = round4(
        (1.15 * scaled_flatness_penalty
            + if neg_dead_end == 0 && neg_void == 0 {
                0.12
            } else {
                0.0
            })
            .clamp(0.0, 1.0),
    );
    let tactical_combo_crispness_centered = round4(
        (empirical_skill - 0.58 + 1.1 * luck_filter + turn_crisp + wave.crisp
            + if has_sanctuary { 0.04 } else { -0.04 }
            + 0.8 * swap_agency
            - 0.4 * mean_fizzle
            - 0.3 * mean_sd)
            .clamp(-0.45, 0.45),
    );

    let core_loop_quality = (0.36 * agency_control
        + 0.2 * brisk_pacing
        + 0.18 * multi_use_card_combo
        + 0.16 * living_spatial_map
        + 0.18 * curated_light_tactical_spark
        + 0.18 * approval_2to4
        - 0.38 * stall_ap_lockout_risk
        - 0.36 * arbitrary_chaos_risk)
        .clamp(-0.4, 1.2);
    let w_centered = (weight - 1.95) / 0.55;
    let conflict_centered = direct_conflict_teeth - 0.35;
    let big_group_flag = 1.0;
    let eff_yr = MATURE_STANDALONE_YEAR;
    let k2010 = ((eff_yr - 2010.0) / 10.0).max(0.0);
    let k2017 = ((eff_yr - 2017.0) / 8.0).max(0.0);
    let k2021 = ((eff_yr - 2021.0) / 4.0).max(0.0);
    let age_norm = (MATURE_STANDALONE_MIN_AGE - 10.0).clamp(-5.0, 6.0) / 4.0;
    let release_era_norm = round4((MATURE_STANDALONE_YEAR - 2005.0) / 20.0);

    let mut dense76 = [0.0f64; 76];
    let base49 = [
        w_centered,
        (play_time_minutes - 36.0) / 18.0,
        (play_time_minutes.max(10.0) / 35.0).ln(),
        brisk_pacing,
        big_group_flag,
        approval_2to4,
        approval_5to6,
        scale_overclaim,
        living_spatial_map,
        multi_use_card_combo,
        direct_conflict_teeth,
        peaceful_cozy_signal,
        agency_control,
        curated_light_tactical_spark,
        arbitrary_chaos_risk,
        stall_ap_lockout_risk,
        aligned_craft,
        ergonomic_legibility,
        character_satire_warmth,
        0.0,
        0.0,
        0.94,
        core_loop_quality.max(0.0) * aligned_craft,
        core_loop_quality.max(0.0) * character_satire_warmth,
        agency_control * (1.0 - arbitrary_chaos_risk),
        brisk_pacing * (1.0 - stall_ap_lockout_risk),
        direct_conflict_teeth * big_group_flag * (1.0 - approval_5to6),
        direct_conflict_teeth * peaceful_cozy_signal,
        w_centered * w_centered,
        (weight - 2.15).max(0.0),
        (1.55 - weight).max(0.0),
        conflict_centered * conflict_centered,
        multi_use_card_combo * agency_control,
        0.0,
        release_era_norm,
        k2010,
        k2017,
        k2021,
        k2017 * w_centered,
        k2017 * direct_conflict_teeth,
        age_norm,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
    ];
    dense76[0..49].copy_from_slice(&base49);
    dense76[49..67].copy_from_slice(&seat_curve_18);
    dense76[67..73].copy_from_slice(&STANDALONE_GRAPH_AND_TIME_6);
    dense76[73..76].copy_from_slice(&NEUTRAL_DEBUT_CREATOR_HALO_3);

    let mut active_tags: HashSet<&'static str> = HashSet::from([
        "m:Hexagon Grid",
        "m:Tile Placement",
        "m:Connections",
        "m:Map Addition",
        "m:Map Deformation",
        "m:Multi-Use Cards",
        "m:Hand Management",
        "m:Variable Player Powers",
        "m:Chaining",
        "m:Take That",
        "m:Race",
        "m:Grid Movement",
        "c:Abstract Strategy",
        "c:Card Game",
        "c:Maze",
        "c:Humor",
        "f:Components: Hexagonal Tiles",
        "f:Components: Multi-Use Cards",
        "f:Components: Miniatures",
        "m:Solo / Solitaire Game",
    ]);
    if axes.board == "open" {
        active_tags.insert("m:Modular Board");
    }
    if know_how_mode != "sanctuary" {
        active_tags.insert("m:Map Reduction");
    }
    if wave.has_open_drafting {
        active_tags.insert("m:Open Drafting");
    }

    let exec = ExecutionDiagnostics {
        ap_turn_drag_incidence: stall_ap_lockout_risk,
        arbitrary_chaos_incidence: round4(
            (arbitrary_chaos_risk
                + 0.12 * excess_live_void_ratio
                + if hm_blind_void < 0.0 { 0.035 } else { 0.0 })
                .clamp(0.0, 1.0),
        ),
        rule_clutter_incidence,
        flat_toothless_incidence,
        mean_take_that_incidence: round4(
            (direct_conflict_teeth * if has_sanctuary { 0.42 } else { 0.78 }).clamp(0.0, 1.0),
        ),
        tactical_combo_crispness_centered,
        craft_loop_coupling_alpha,
    };

    Ok((dense76, active_tags, exec))
}
