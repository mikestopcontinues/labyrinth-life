use super::model::WithinGameReviewModel;
use super::round4;
use lablife_core::SpecHash;

pub const MATURE_STANDALONE_YEAR: f64 = 2022.0;
pub const MATURE_STANDALONE_MIN_AGE: f64 = 12.0;

/// Ordered 76 dense feature specs with monotonicity sign constraints (`-1`, `0`, `1`).
pub const DENSE_FEATURE_SPECS: [(&str, i8); 76] = [
    ("weight_centered", 0),
    ("play_time_centered", 0),
    ("log_play_time", 0),
    ("brisk_pacing", 1),
    ("big_group_flag", 0),
    ("community_2to4_approval", 1),
    ("community_5to6_approval", 1),
    ("scale_overclaim", -1),
    ("living_spatial_map", 1),
    ("multi_use_card_combo", 1),
    ("direct_conflict_teeth", 0),
    ("peaceful_cozy_signal", 0),
    ("agency_control", 1),
    ("curated_light_tactical_spark", 1),
    ("arbitrary_chaos_risk", -1),
    ("stall_ap_lockout_risk", -1),
    ("craft_visual_presence", 1),
    ("ergonomic_legibility", 1),
    ("character_satire_warmth", 1),
    ("sterile_nameless_abstract", -1),
    ("fomo_withheld_risk", -1),
    ("honest_expectation_framing", 1),
    ("core_loop_x_craft", 1),
    ("core_loop_x_warmth", 1),
    ("agency_x_low_chaos", 1),
    ("brisk_x_low_stall", 1),
    ("conflict_x_big_group_unfit", -1),
    ("conflict_x_peaceful_clash", -1),
    ("weight_centered_sq", 0),
    ("weight_hinge_above_215", 0),
    ("weight_hinge_below_155", -1),
    ("conflict_centered_sq", 0),
    ("combo_x_agency", 1),
    ("sterile_x_low_agency", -1),
    ("release_era_norm", 0),
    ("era_knot_2010", 0),
    ("era_knot_2017", 0),
    ("era_knot_2021", 0),
    ("era_2017_x_weight", 0),
    ("era_2017_x_conflict", 0),
    ("min_age_norm", 0),
    ("pre_2005_vintage", 0),
    ("is_sequel_or_collector", 0),
    ("is_pure_coop", 0),
    ("is_collectible_or_lcg", 0),
    ("is_licensed_major_ip", 0),
    ("is_meta_system_umbrella", 0),
    ("early_honeymoon_scarcity", 1),
    ("uncredited_entry_flag", -1),
    ("seat_supported_1p", 0),
    ("seat_supported_2p", 0),
    ("seat_supported_3p", 0),
    ("seat_supported_4p", 0),
    ("seat_supported_5p", 0),
    ("seat_supported_6p", 0),
    ("in_box_best_1p", 1),
    ("in_box_best_2p", 1),
    ("in_box_best_3p", 1),
    ("in_box_best_4p", 1),
    ("in_box_best_5p", 1),
    ("in_box_best_6p", 1),
    ("in_box_not_rec_excess_1p", -1),
    ("in_box_not_rec_excess_2p", -1),
    ("in_box_not_rec_excess_3p", -1),
    ("in_box_not_rec_excess_4p", -1),
    ("in_box_not_rec_excess_5p", -1),
    ("in_box_not_rec_excess_6p", -1),
    ("has_reimplementation_lineage", 0),
    ("log_integrations_count", 0),
    ("has_compilation_lineage", 0),
    ("max_over_min_time_ratio", 0),
    ("minutes_per_extra_player", 0),
    ("language_dependence_norm", 0),
    ("lofo_designer_halo", 1),
    ("lofo_publisher_halo", 1),
    ("lofo_artist_halo", 1),
];

#[derive(Debug, Clone, Copy)]
pub struct ExecutionDiagnostics {
    pub ap_turn_drag_incidence: f64,
    pub arbitrary_chaos_incidence: f64,
    pub rule_clutter_incidence: f64,
    pub flat_toothless_incidence: f64,
    pub mean_take_that_incidence: f64,
    pub tactical_combo_crispness_centered: f64,
    pub craft_loop_coupling_alpha: f64,
}

/// Exact double-lane 32-bit FNV-1a feature registry hash matching `computeFeatureSpecHash`,
/// returned as a branded [`SpecHash`].
#[must_use]
pub fn compute_feature_spec_hash_id(selected_tags: &[String]) -> SpecHash {
    let mut h1: u32 = 0x811c_9dc5;
    let mut h2: u32 = 0x0100_0193;
    let feed = |i: usize, name: &str, sign: i8, h1: &mut u32, h2: &mut u32| {
        let token = format!("{i}:{name}:{sign};");
        for b in token.bytes() {
            let code = u32::from(b);
            *h1 ^= code;
            *h1 = h1.wrapping_mul(0x0100_0193);
            *h2 ^= code ^ (((i + 1) & 0xff) as u32);
            *h2 = h2.wrapping_mul(0x85eb_ca6b);
        }
    };
    for (i, &(name, sign)) in DENSE_FEATURE_SPECS.iter().enumerate() {
        feed(i, name, sign, &mut h1, &mut h2);
    }
    for (k, tag) in selected_tags.iter().enumerate() {
        let full = format!("tag:{tag}");
        feed(DENSE_FEATURE_SPECS.len() + k, &full, 0, &mut h1, &mut h2);
    }
    SpecHash::from_u64_hex((u64::from(h1) << 32) | u64::from(h2))
}

/// Exact double-lane 32-bit FNV-1a feature registry hash matching `computeFeatureSpecHash`.
#[must_use]
pub fn compute_feature_spec_hash(selected_tags: &[String]) -> String {
    compute_feature_spec_hash_id(selected_tags).into_inner()
}

#[must_use]
pub fn compute_within_game_exec_delta(
    exec: &ExecutionDiagnostics,
    rm: &WithinGameReviewModel,
) -> f64 {
    let d_ap = exec.ap_turn_drag_incidence.clamp(0.0, 1.0) - rm.baseline_ap_rate.clamp(0.02, 0.25);
    let d_chaos =
        exec.arbitrary_chaos_incidence.clamp(0.0, 1.0) - rm.baseline_chaos_rate.clamp(0.02, 0.28);
    let d_clutter =
        exec.rule_clutter_incidence.clamp(0.0, 1.0) - rm.baseline_clutter_rate.clamp(0.02, 0.25);
    let d_flat =
        exec.flat_toothless_incidence.clamp(0.0, 1.0) - rm.baseline_flat_rate.clamp(0.01, 0.2);
    let d_mean = (exec.mean_take_that_incidence.clamp(0.0, 1.0)
        - rm.baseline_mean_take_that_rate.clamp(0.05, 0.35))
    .max(0.0);
    let crisp = exec.tactical_combo_crispness_centered.clamp(-0.5, 0.5);
    let alpha = exec.craft_loop_coupling_alpha.clamp(0.0, 1.0);

    let direct = rm.ap_downtime_beta * d_ap
        + rm.chaos_random_beta * d_chaos
        + rm.rule_clutter_beta * d_clutter
        + rm.flat_toothless_beta * d_flat
        + rm.take_that_mean_beta * d_mean
        + (rm.agency_combo_beta + 0.25 * rm.good_chaos_fun_beta) * crisp;

    // `rule_clutter` is priced strictly once via `rm.rule_clutter_beta * d_clutter` so
    // `craft_cancel` and `compound_collapse` never double-count or bleed onto clutter.
    let excess_defect_load =
        (0.32 * d_chaos.max(0.0) + 0.28 * d_ap.max(0.0) + 0.22 * d_flat.max(0.0)).clamp(0.0, 1.0);
    let craft_cancel = -alpha * (1.25 * rm.visual_praise_beta.max(0.0)) * excess_defect_load;
    let compound_collapse = -0.55 * (excess_defect_load - 0.24).max(0.0).powf(1.35);
    round4(direct + craft_cancel + compound_collapse)
}

#[cfg(test)]
mod tests {
    use super::{ExecutionDiagnostics, compute_within_game_exec_delta};
    use crate::cqr::model::WithinGameReviewModel;
    use crate::overhead::{RULE_CLUTTER_BETA, RUNTIME_BASELINE_CLUTTER_RATE};

    fn sample_review_model() -> WithinGameReviewModel {
        WithinGameReviewModel {
            total_ratings_demeaned: 1_080_452.0,
            total_substantive_comments: 177_485.0,
            ap_downtime_beta: -0.45,
            chaos_random_beta: -0.42,
            rule_clutter_beta: RULE_CLUTTER_BETA,
            flat_toothless_beta: -0.35,
            take_that_mean_beta: -0.25,
            visual_praise_beta: 0.2879,
            agency_combo_beta: 0.31,
            good_chaos_fun_beta: 0.12,
            baseline_ap_rate: 0.063,
            baseline_chaos_rate: 0.0806,
            baseline_clutter_rate: RUNTIME_BASELINE_CLUTTER_RATE,
            baseline_flat_rate: 0.0277,
            baseline_mean_take_that_rate: 0.1215,
        }
    }

    #[test]
    fn clutter_slope_stays_exact_with_zero_craft_cancel_or_collapse_bleed() {
        let rm = sample_review_model();
        // Place non-clutter excess defect load at 0.235 (just under the 0.24 collapse knee):
        // previously `+ 0.18 * d_clutter` pushed this past 0.24 and added craft_cancel too.
        let mk_exec = |clutter: f64, elevated_defects: bool| ExecutionDiagnostics {
            ap_turn_drag_incidence: rm.baseline_ap_rate + if elevated_defects { 0.30 } else { 0.0 },
            arbitrary_chaos_incidence: rm.baseline_chaos_rate
                + if elevated_defects { 0.30 } else { 0.0 },
            rule_clutter_incidence: clutter,
            flat_toothless_incidence: rm.baseline_flat_rate
                + if elevated_defects { 0.25 } else { 0.0 },
            mean_take_that_incidence: rm.baseline_mean_take_that_rate,
            tactical_combo_crispness_centered: 0.0,
            craft_loop_coupling_alpha: 0.5,
        };
        for elevated in [false, true] {
            let base =
                compute_within_game_exec_delta(&mk_exec(rm.baseline_clutter_rate, elevated), &rm);
            let plus_10 = compute_within_game_exec_delta(
                &mk_exec(rm.baseline_clutter_rate + 0.10, elevated),
                &rm,
            );
            let plus_50 = compute_within_game_exec_delta(
                &mk_exec(rm.baseline_clutter_rate + 0.50, elevated),
                &rm,
            );
            let d10 = plus_10 - base;
            let d50 = plus_50 - base;
            assert!(
                (d10 - -0.0383).abs() < 1e-9,
                "elevated={elevated} +0.10 clutter delta {d10} != -0.0383 (round4(-0.03834))"
            );
            assert!(
                (d50 - -0.1917).abs() < 1e-9,
                "elevated={elevated} +0.50 clutter delta {d50} != -0.1917 (exact 0.5 * -0.3834)"
            );
        }
    }
}
