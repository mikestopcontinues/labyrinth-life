use super::specs::{ExecutionDiagnostics, MATURE_STANDALONE_MIN_AGE, MATURE_STANDALONE_YEAR};
use super::wave_features::AxisProjections;
use super::{CqrAudienceSummaryInput, CqrTelemetryInput, js_round, round4};
use crate::axes::RulesetAxes;
use crate::error::AudienceResult;
use std::collections::HashSet;

const STANDALONE_GRAPH_AND_TIME_6: [f64; 6] = [0.0, 0.0, 0.0, 0.45, 0.12, 0.25];
const NEUTRAL_DEBUT_CREATOR_HALO_3: [f64; 3] = [0.0, 0.0, 0.0];

struct PacingSummary {
    sd_frac: f64,
    empirical_skill: f64,
    dead_turn_excess: f64,
    sec_per_turn_4p: f64,
    est_turns_4p: f64,
    play_time_minutes: f64,
    brisk_pacing: f64,
}

fn compute_pacing(p: &AxisProjections<'_>, ai: &CqrTelemetryInput) -> PacingSummary {
    let sd_frac = (ai.sd_pct / 100.0).clamp(0.0, 1.0);
    let empirical_skill = (0.16 + 0.62 * (ai.skill.clamp(0.0, 100.0) / 100.0)).clamp(0.08, 0.88);
    let dead_turn_excess = match ai.scoring_rate {
        Some(sr) => (0.55 - sr).clamp(0.0, 0.35),
        None => ((90.0 - ai.pacing.clamp(30.0, 100.0)) / 180.0).clamp(0.0, 0.25),
    };
    let sec_per_turn_4p =
        p.base_sec_4p + p.steps_sec + p.wave.sec_4p + if p.infinite_playmat { -2.0 } else { 0.0 };
    let est_turns_4p = (ai.turns * 0.93).clamp(10.0, 160.0);
    let play_time_minutes = js_round(((est_turns_4p * sec_per_turn_4p) / 60.0).clamp(10.0, 120.0));
    let brisk_pacing = round4(
        (1.0 - (play_time_minutes - 22.0).max(0.0) / 68.0 - 0.22 * dead_turn_excess)
            .clamp(0.0, 1.0),
    );
    PacingSummary {
        sd_frac,
        empirical_skill,
        dead_turn_excess,
        sec_per_turn_4p,
        est_turns_4p,
        play_time_minutes,
        brisk_pacing,
    }
}

struct SeatCurveSummary {
    approval_2to4: f64,
    approval_5to6: f64,
    scale_overclaim: f64,
    sweet_max: usize,
    seat_curve_18: [f64; 18],
}

/// Canonical 1-5P + 8 Bold-Hue Minis box framing:
/// - Loop strictly over supported multiplayer seats 2..=5 (no hardcoded 6P downtime leak).
/// - Anchor 1P seat curve empirically from Wave-5.5 crowned solo champions (`best=0.34, notRec=0.11`).
fn compute_seat_curves(p: &AxisProjections<'_>, pacing: &PacingSummary) -> SeatCurveSummary {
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
                if p.wave.is_twin_2p {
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
        let seat_turns = (pacing.est_turns_4p * turns_scale).max(8.0);
        let seat_sec_per_turn =
            pacing.sec_per_turn_4p * 0.72 + (p_count.saturating_sub(3) as f64) * 2.1;
        let seat_min = (seat_turns * seat_sec_per_turn * 1.18) / 60.0;
        let wait_sec = ((p_count - 1) as f64) * seat_sec_per_turn;
        let downtime_pen = ((wait_sec - 120.0) / 110.0).clamp(0.0, 1.0);
        let duration_pen = ((seat_min - 45.0) / 40.0).clamp(0.0, 1.0);
        let sd_pen = (1.85 * pacing.sd_frac).clamp(0.0, 1.0);
        let two_p_solitaire = if p_count == 2 {
            (if p.wave.is_twin_2p { 0.02f64 } else { 0.10f64 } - 0.35 * p.fresh_spatial).max(0.0)
        } else {
            0.0
        };
        let crowd_chaos = if p_count >= 5 {
            0.115 * ((p_count - 4) as f64) * p.cmd_crowd_factor
                + p.steps_chaos * ((p_count - 4) as f64)
        } else {
            0.0
        };
        let quality = (0.78 + 0.22 * pacing.empirical_skill
            - 0.34 * downtime_pen
            - 0.24 * duration_pen
            - 0.48 * sd_pen
            - two_p_solitaire
            - crowd_chaos
            - 0.35 * (p.swap_ap_tax + p.wave.ap_tax))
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

    SeatCurveSummary {
        approval_2to4: round4(sum_24 / 3.0),
        approval_5to6: round4(sum_56 / (cnt_56.max(1) as f64)),
        scale_overclaim: round4(
            ((max_box_players.saturating_sub(sweet_max) as f64) / 4.0).clamp(0.0, 1.0),
        ),
        sweet_max,
        seat_curve_18,
    }
}

struct LatentMetrics {
    weight: f64,
    play_time_minutes: f64,
    brisk_pacing: f64,
    living_spatial_map: f64,
    multi_use_card_combo: f64,
    direct_conflict_teeth: f64,
    peaceful_cozy_signal: f64,
    agency_control: f64,
    curated_light_tactical_spark: f64,
    arbitrary_chaos_risk: f64,
    stall_ap_lockout_risk: f64,
    aligned_craft: f64,
    ergonomic_legibility: f64,
    character_satire_warmth: f64,
    core_loop_quality: f64,
}

fn compute_latent_and_exec(
    axes: &RulesetAxes,
    p: &AxisProjections<'_>,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
    pacing: &PacingSummary,
    seats: &SeatCurveSummary,
) -> (LatentMetrics, ExecutionDiagnostics) {
    let neg_channels = f64::from(p.neg_mismatch + p.neg_dead_end + p.neg_void);
    let mean_sd = 0.9 * pacing.sd_frac;
    let mean_dl = 0.1 * pacing.sd_frac;
    let mean_fizzle =
        (0.1 - 0.075 * (ai.fairness.clamp(0.0, 100.0) / 100.0) - p.power_fizzle_relief)
            .clamp(0.012, 0.14);
    let loss_frac = (ai.loss_pct / 100.0).clamp(0.0, 1.0);
    let mean_hazards = (loss_frac * ai.turns.max(8.0)).max(0.4);

    let excess_live_void_per_100t = (ai.vl - 0.58).max(0.0);
    let wall_dodge_term = 0.16 * (ai.ded / 1.1).clamp(0.0, 1.6);
    let live_void_exploit_term = 0.22 * (excess_live_void_per_100t / 1.0).clamp(0.0, 1.6);
    let scaled_exploit_penalty = (wall_dodge_term + live_void_exploit_term).clamp(0.0, 0.45);

    let scaled_flatness_penalty = if p.neg_dead_end == 0 && p.neg_mismatch == 0 && p.neg_void == 0 {
        0.36
    } else if p.neg_dead_end == 0 && p.neg_mismatch == 0 {
        0.25
    } else if p.neg_dead_end == 0 {
        0.12
    } else if p.neg_void == 0 && p.neg_mismatch == 0 {
        0.03
    } else {
        0.0
    };

    let derived_loss_penalty =
        (0.45 * loss_frac + 0.65 * audience.loss_aversion.clamp(0.0, 1.0)).clamp(0.0, 0.95);

    let computed_teach_min = (4.64
        + p.turn_teach
        + p.board_teach
        + p.hm_teach
        + if p.know_how_mode == "remove-and-draw" {
            0.28
        } else {
            0.0
        }
        + match axes.sanctuary_slot.as_str() {
            "know-how" => 0.18,
            "deviance" | "luck" => 0.14,
            _ => 0.0,
        }
        + p.cmd_teach
        + p.luck_teach
        + p.power_teach
        + p.fresh_teach
        + p.swap_teach
        + p.deck_teach
        + p.wave.teach_min
        + 0.16 * (neg_channels - 2.0).max(0.0))
    .max(2.5);
    let teach_extra = (computed_teach_min - 4.64).max(0.0);

    let excess_live_void_ratio = (excess_live_void_per_100t / 1.0).clamp(0.0, 1.8);
    let unprinted_legib_tax = if p.know_how_mode == "remove-and-draw" {
        0.032
    } else {
        0.0
    } + p.hm_legib_tax
        + p.fresh_clutter
        + p.swap_legib_tax
        + p.wave.legib_tax;
    let unprinted_hesit_tax = if p.know_how_mode == "remove-and-draw" {
        0.016
    } else {
        0.0
    } + if neg_channels >= 3.0 { 0.024 } else { 0.0 }
        + 0.6 * p.fresh_clutter;

    let weight = round4(
        (1.5 + 0.025 * 16.0
            + if p.is_choice { 0.11 } else { 0.0 }
            + if p.has_sanctuary { 0.03 } else { 0.0 }
            + 0.025 * neg_channels.min(2.0)
            + if p.infinite_playmat { 0.02 } else { 0.0 }
            + 0.08 * teach_extra
            + 0.35 * unprinted_legib_tax)
            .clamp(1.2, 3.2),
    );
    let living_spatial_map = round4(
        (p.board_spatial + p.fresh_spatial + p.steps_spatial
            - 0.34 * scaled_exploit_penalty
            - 0.42 * scaled_flatness_penalty)
            .clamp(0.35, 0.96),
    );
    let agency_control = round4(
        (0.42
            + 0.38 * pacing.empirical_skill
            + p.turn_agency
            + if p.has_sanctuary { 0.02 } else { 0.0 }
            + p.power_agency
            + p.fresh_agency
            + p.swap_agency
            + p.wave.agency
            + p.luck_filter
            + p.hm_blind_void
            + p.hm_soft_wall
            - 0.18 * pacing.dead_turn_excess
            - 0.35 * mean_sd
            - 0.25 * mean_fizzle
            - 0.16 * derived_loss_penalty
            - 0.36 * scaled_exploit_penalty
            - 0.38 * scaled_flatness_penalty)
            .clamp(0.08, 0.98),
    );
    let stall_ap_lockout_risk = round4(
        (0.04
            + 0.55 * mean_dl
            + 0.38 * mean_sd
            + 0.28 * ((pacing.est_turns_4p + p.steps_sec * 0.8 - 36.0) / 28.0).clamp(0.0, 1.0)
            + 0.32 * derived_loss_penalty
            + 0.05 * (neg_channels - 1.0).max(0.0) * (mean_hazards / 6.0).clamp(0.0, 1.0)
            + 0.07 * (5usize.saturating_sub(seats.sweet_max) as f64)
            + 0.14 * excess_live_void_ratio
            + p.swap_ap_tax
            + p.wave.ap_tax
            + unprinted_hesit_tax)
            .clamp(0.02, 0.95),
    );

    let theft_sharpness = 0.2
        + if axes.sanctuary_slot == "deviance" {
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
        ((0.24f64 + p.cmd_sharpness + theft_sharpness) * wall_trap_teeth_factor).clamp(0.08, 0.95),
    );
    let peaceful_cozy_signal = round4((0.08 + 1.55 * scaled_flatness_penalty).clamp(0.08, 0.72));
    let arbitrary_chaos_risk = round4(
        (0.08
            + 0.32 * mean_sd
            + 0.22 * derived_loss_penalty
            + 0.32 * scaled_exploit_penalty
            + if p.has_sanctuary { 0.0 } else { 0.025 }
            + p.cmd_active_chaos
            + p.luck_chaos
            + p.deck_chaos
            + p.steps_chaos
            + p.swap_chaos
            + p.wave.chaos
            - p.luck_filter)
            .clamp(0.03, 0.88),
    );

    let core_loop_health =
        (0.45 * agency_control + 0.25 * pacing.brisk_pacing + 0.3 * living_spatial_map
            - 0.35 * stall_ap_lockout_risk
            - 0.28 * arbitrary_chaos_risk)
            .clamp(0.0, 1.0);
    let craft_loop_coupling_alpha = 0.5;
    let coupling_multiplier = 1.0
        - craft_loop_coupling_alpha * (1.0 - (0.35 + 0.72 * core_loop_health).clamp(0.35, 1.05));
    let effective_craft = ((0.9 + p.board_table_bonus) * coupling_multiplier).clamp(0.15, 0.98);
    let aligned_craft = round4((0.12 + 0.84 * effective_craft).clamp(0.12, 0.92));
    let character_satire_warmth =
        round4((0.84 * (0.5 + 0.5 * coupling_multiplier)).clamp(0.15, 0.96));
    let multi_use_card_combo = round4((0.72f64 + 0.012 * 16.0).clamp(0.4, 0.95));
    let curated_light_tactical_spark = round4(
        (pacing.brisk_pacing
            * (0.32 * multi_use_card_combo
                + 0.26 * agency_control
                + 0.22 * aligned_craft
                + 0.16 * character_satire_warmth))
            .clamp(0.0, 1.0),
    );
    let ergonomic_legibility =
        round4((0.91 + p.board_table_bonus * 0.5 - unprinted_legib_tax).clamp(0.2, 0.98));

    let rule_clutter_incidence = round4(
        (0.03
            + 0.11 * teach_extra
            + 2.1 * unprinted_legib_tax
            + if neg_channels >= 3.0 { 0.14 } else { 0.0 })
        .clamp(0.0, 1.0),
    );
    let flat_toothless_incidence = round4(
        (1.15 * scaled_flatness_penalty
            + if p.neg_dead_end == 0 && p.neg_void == 0 {
                0.12
            } else {
                0.0
            })
        .clamp(0.0, 1.0),
    );
    let tactical_combo_crispness_centered = round4(
        (pacing.empirical_skill - 0.58
            + 1.1 * p.luck_filter
            + p.turn_crisp
            + p.wave.crisp
            + if p.has_sanctuary { 0.04 } else { -0.04 }
            + 0.8 * p.swap_agency
            - 0.4 * mean_fizzle
            - 0.3 * mean_sd)
            .clamp(-0.45, 0.45),
    );
    let core_loop_quality = (0.36 * agency_control
        + 0.2 * pacing.brisk_pacing
        + 0.18 * multi_use_card_combo
        + 0.16 * living_spatial_map
        + 0.18 * curated_light_tactical_spark
        + 0.18 * seats.approval_2to4
        - 0.38 * stall_ap_lockout_risk
        - 0.36 * arbitrary_chaos_risk)
        .clamp(-0.4, 1.2);

    let latent = LatentMetrics {
        weight,
        play_time_minutes: pacing.play_time_minutes,
        brisk_pacing: pacing.brisk_pacing,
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
        core_loop_quality,
    };
    let exec = ExecutionDiagnostics {
        ap_turn_drag_incidence: stall_ap_lockout_risk,
        arbitrary_chaos_incidence: round4(
            (arbitrary_chaos_risk
                + 0.12 * excess_live_void_ratio
                + if p.hm_blind_void < 0.0 { 0.035 } else { 0.0 })
            .clamp(0.0, 1.0),
        ),
        rule_clutter_incidence,
        flat_toothless_incidence,
        mean_take_that_incidence: round4(
            (direct_conflict_teeth * if p.has_sanctuary { 0.42 } else { 0.78 }).clamp(0.0, 1.0),
        ),
        tactical_combo_crispness_centered,
        craft_loop_coupling_alpha,
    };
    (latent, exec)
}

fn assemble_dense76(l: &LatentMetrics, seats: &SeatCurveSummary) -> [f64; 76] {
    let w_centered = (l.weight - 1.95) / 0.55;
    let conflict_centered = l.direct_conflict_teeth - 0.35;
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
        (l.play_time_minutes - 36.0) / 18.0,
        (l.play_time_minutes.max(10.0) / 35.0).ln(),
        l.brisk_pacing,
        big_group_flag,
        seats.approval_2to4,
        seats.approval_5to6,
        seats.scale_overclaim,
        l.living_spatial_map,
        l.multi_use_card_combo,
        l.direct_conflict_teeth,
        l.peaceful_cozy_signal,
        l.agency_control,
        l.curated_light_tactical_spark,
        l.arbitrary_chaos_risk,
        l.stall_ap_lockout_risk,
        l.aligned_craft,
        l.ergonomic_legibility,
        l.character_satire_warmth,
        0.0,
        0.0,
        0.94,
        l.core_loop_quality.max(0.0) * l.aligned_craft,
        l.core_loop_quality.max(0.0) * l.character_satire_warmth,
        l.agency_control * (1.0 - l.arbitrary_chaos_risk),
        l.brisk_pacing * (1.0 - l.stall_ap_lockout_risk),
        l.direct_conflict_teeth * big_group_flag * (1.0 - seats.approval_5to6),
        l.direct_conflict_teeth * l.peaceful_cozy_signal,
        w_centered * w_centered,
        (l.weight - 2.15).max(0.0),
        (1.55 - l.weight).max(0.0),
        conflict_centered * conflict_centered,
        l.multi_use_card_combo * l.agency_control,
        0.0,
        release_era_norm,
        k2010,
        k2017,
        k2021,
        k2017 * w_centered,
        k2017 * l.direct_conflict_teeth,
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
    dense76[49..67].copy_from_slice(&seats.seat_curve_18);
    dense76[67..73].copy_from_slice(&STANDALONE_GRAPH_AND_TIME_6);
    dense76[73..76].copy_from_slice(&NEUTRAL_DEBUT_CREATOR_HALO_3);
    dense76
}

pub(super) const STATIC_ACTIVE_TAGS: [&str; 20] = [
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
];

#[derive(Debug, Clone, Copy)]
pub(super) struct DynamicTagFlags {
    pub modular_board: bool,
    pub map_reduction: bool,
    pub open_drafting: bool,
}

fn dynamic_tag_flags(axes: &RulesetAxes, p: &AxisProjections<'_>) -> DynamicTagFlags {
    DynamicTagFlags {
        modular_board: axes.board == "open",
        map_reduction: p.know_how_mode != "sanctuary",
        open_drafting: p.wave.has_open_drafting,
    }
}

pub(super) fn project_ruleset_fast(
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
) -> AudienceResult<([f64; 76], DynamicTagFlags, ExecutionDiagnostics)> {
    let proj = AxisProjections::parse(axes)?;
    let pacing = compute_pacing(&proj, ai);
    let seats = compute_seat_curves(&proj, &pacing);
    let (latent, exec) = compute_latent_and_exec(axes, &proj, ai, audience, &pacing, &seats);
    let dense76 = assemble_dense76(&latent, &seats);
    let flags = dynamic_tag_flags(axes, &proj);
    Ok((dense76, flags, exec))
}

pub fn project_ruleset_internal(
    axes: &RulesetAxes,
    ai: &CqrTelemetryInput,
    audience: &CqrAudienceSummaryInput,
) -> AudienceResult<([f64; 76], HashSet<&'static str>, ExecutionDiagnostics)> {
    let (dense76, flags, exec) = project_ruleset_fast(axes, ai, audience)?;
    let mut active_tags: HashSet<&'static str> = HashSet::from(STATIC_ACTIVE_TAGS);
    if flags.modular_board {
        active_tags.insert("m:Modular Board");
    }
    if flags.map_reduction {
        active_tags.insert("m:Map Reduction");
    }
    if flags.open_drafting {
        active_tags.insert("m:Open Drafting");
    }
    Ok((dense76, active_tags, exec))
}
