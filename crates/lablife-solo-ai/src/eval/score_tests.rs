use super::summarize_results;
use crate::agents::SoloAgentTier;
use crate::eval::SoloGameResult;
use lablife_rules::types::Power;
use lablife_solo::config::{DefenseSlot, SoloConfig};
use std::collections::BTreeMap;

fn dummy_result(offered_kh: u32, picked_kh: u32) -> SoloGameResult {
    let mut power_offered = [0u32; 16];
    let mut power_picked = [0u32; 16];
    power_offered[Power::KnowHow.index()] = offered_kh;
    power_picked[Power::KnowHow.index()] = picked_kh;
    SoloGameResult {
        seed: "s".into(),
        won: true,
        defeat_reason: None,
        turns: 12,
        steps: 50,
        progress_norm: 1.0,
        zero_exit_rate: 0.0,
        pure_rotary_rate: 0.0,
        stall_rotary_rate: 0.0,
        unique_coord_ratio: 1.0,
        scoring_entries: 4,
        unique_scored_coords_cnt: 4,
        charm_cmd_offered: 2,
        charm_cmd_picked: 1,
        sanctuary_uses: 1,
        power_offered,
        power_picked,
        clutch: false,
        walking_dead_frac: 0.0,
        solved_ahead_frac: 0.0,
        avg_q_gap: 0.05,
        avg_q_consequence: 0.08,
        max_no_progress_streak: 1,
        mode_metrics: BTreeMap::new(),
    }
}

#[test]
fn summarize_results_gates_sanctuary_pick_rate_on_defense_slot() {
    let res = vec![dummy_result(4, 3)];

    let mut cfg_sanc = SoloConfig::patron_tour_baseline();
    cfg_sanc.common.defense_slot = DefenseSlot::Sanctuary;
    let sum_sanc = summarize_results(&cfg_sanc, SoloAgentTier::Greedy, &res);
    assert_eq!(
        sum_sanc.mode_metrics.get("sanctuary_pick_rate"),
        Some(&0.75)
    );
    assert!(!sum_sanc.mode_metrics.contains_key("know_how_pick_rate"));

    let mut cfg_kh = SoloConfig::patron_tour_baseline();
    cfg_kh.common.defense_slot = DefenseSlot::KnowHow;
    let sum_kh = summarize_results(&cfg_kh, SoloAgentTier::Greedy, &res);
    assert_eq!(sum_kh.mode_metrics.get("know_how_pick_rate"), Some(&0.75));
    assert!(
        !sum_kh.mode_metrics.contains_key("sanctuary_pick_rate"),
        "KnowHow slot must NOT emit mislabeled sanctuary_pick_rate"
    );
}

fn summary_fixture(tier: &str, win_rate: f32, prog: f32) -> crate::eval::SoloEvalSummary {
    let mut mode_metrics = BTreeMap::new();
    mode_metrics.insert("avg_q_consequence".into(), 0.14);
    mode_metrics.insert("power_entropy_norm".into(), 0.977);
    mode_metrics.insert("worst3_power_pick_rate".into(), 0.27);
    mode_metrics.insert("victory_lap_frac".into(), 0.04);
    mode_metrics.insert("live_finish_rate".into(), 0.38);
    crate::eval::SoloEvalSummary {
        config_id: "cfg".into(),
        archetype: "shadow-hunt".into(),
        label: "fixture".into(),
        agent_tier: tier.into(),
        num_games: 64,
        win_rate,
        avg_turns: 16.0,
        avg_progress_norm: prog,
        zero_exit_rate: 0.05,
        pure_rotary_rate: 0.15,
        stall_rotary_rate: 0.02,
        unique_coord_ratio: 0.72,
        charm_cmd_pick_rate: 0.48,
        charm_cmd_offer_rate: 2.0,
        sanctuary_use_rate: 0.3,
        clutch_rate: 0.22,
        walking_dead_frac: 0.06,
        avg_q_gap: 0.09,
        avg_max_no_progress: 3.0,
        min_power_pick_rate: 0.18,
        defeat_reasons: BTreeMap::new(),
        power_offered: [10; 16],
        power_picked: [5; 16],
        mode_metrics,
    }
}

#[test]
fn screen_score_ranks_r3_above_cozy_r1_without_pol_inversion() {
    let r3 = super::compute_solo_screen_score(
        &summary_fixture("rnd", 0.02, 0.22),
        &summary_fixture("grd", 0.16, 0.48),
        &summary_fixture("clb32", 0.42, 0.68),
    );
    let r1_cozy = super::compute_solo_screen_score(
        &summary_fixture("rnd", 0.14, 0.42),
        &summary_fixture("grd", 0.34, 0.62),
        &summary_fixture("clb32", 0.72, 0.85),
    );
    assert!(
        r3.total > r1_cozy.total + 10.0,
        "expected r3 ({:.2}) >> r1_cozy ({:.2})",
        r3.total,
        r1_cozy.total
    );
    assert_eq!(r3.sf, 0.0);
    assert_eq!(r3.mn, 0.0);
    assert!(r3.tn > r1_cozy.tn);
}

#[test]
fn mn_eb_jsd_shrinks_null_noise_and_distinguishes_jsd_scale() {
    let rnd = summary_fixture("rnd", 0.02, 0.22);
    let grd = summary_fixture("grd", 0.16, 0.48);
    let clb = summary_fixture("clb32", 0.42, 0.68);
    let exp = summary_fixture("exp128", 0.72, 0.85);
    let orc = summary_fixture("orc128", 0.88, 0.94);

    let mn_of = |sig: super::SoloAblationSignal| {
        super::compute_solo_score(&rnd, &grd, &clb, Some(&exp), Some(&orc), &[sig]).mn
    };
    let identity = mn_of(super::SoloAblationSignal {
        kind: "id".into(),
        win_delta: 0.0,
        win_delta_se: 0.0,
        prog_delta: 0.0,
        play_card_jsd: 0.0,
    });
    assert_eq!(identity, 0.0);

    let noisy_null = mn_of(super::SoloAblationSignal {
        kind: "null".into(),
        win_delta: 0.06,
        win_delta_se: 0.06,
        prog_delta: 0.015,
        play_card_jsd: 0.0,
    });
    assert!(
        noisy_null < 10.0,
        "1-SE null rule must shrink well below 10, got {noisy_null:.2}"
    );

    let numeric_only = mn_of(super::SoloAblationSignal {
        kind: "num".into(),
        win_delta: 0.18,
        win_delta_se: 0.036,
        prog_delta: 0.10,
        play_card_jsd: 0.0,
    });
    assert!(
        (20.0..=32.0).contains(&numeric_only),
        "strong pure-numeric nerf must still register cleanly (20..=32), got {numeric_only:.2}"
    );

    let weak_jsd = mn_of(super::SoloAblationSignal {
        kind: "weak".into(),
        win_delta: 0.08,
        win_delta_se: 0.04,
        prog_delta: 0.03,
        play_card_jsd: 0.055,
    });
    let strong_jsd = mn_of(super::SoloAblationSignal {
        kind: "strong".into(),
        win_delta: 0.12,
        win_delta_se: 0.04,
        prog_delta: 0.03,
        play_card_jsd: 0.35,
    });
    assert!(
        strong_jsd > weak_jsd + 35.0,
        "smooth JSD scale must separate weak ({weak_jsd:.1}) from strong ({strong_jsd:.1})"
    );

    // Non-finite `win_delta_se` (`NaN` / `INFINITY`) must stay finite and match unshrunk `se = 0.0`.
    let zero_se = mn_of(super::SoloAblationSignal {
        kind: "zero_se".into(),
        win_delta: 0.12,
        win_delta_se: 0.0,
        prog_delta: 0.04,
        play_card_jsd: 0.10,
    });
    for bad_se in [f32::NAN, f32::INFINITY, -0.05] {
        let got = mn_of(super::SoloAblationSignal {
            kind: "bad_se".into(),
            win_delta: 0.12,
            win_delta_se: bad_se,
            prog_delta: 0.04,
            play_card_jsd: 0.10,
        });
        assert!(got.is_finite(), "non-finite/neg SE {bad_se} yielded {got}");
        assert!(
            (got - zero_se).abs() < 1e-6,
            "SE {bad_se} should fall back to win_shrink=1.0 ({zero_se}), got {got}"
        );
    }
}

#[test]
fn paired_win_delta_se_computes_exact_mcnemar_se_and_handles_unequal_lengths() {
    let mut a = dummy_result(0, 0);
    let mut b = dummy_result(0, 0);
    a.won = true;
    b.won = false;
    let base = vec![a.clone(), a.clone(), b.clone(), b.clone()];
    let same = base.clone();
    assert_eq!(super::paired_win_delta_se(&base, &same), 0.0);

    // 1 discordant pair out of 4 -> sqrt(1) / 4 = 0.25
    let one_flip = vec![a.clone(), b.clone(), b.clone(), b.clone()];
    assert!((super::paired_win_delta_se(&base, &one_flip) - 0.25).abs() < 1e-6);

    // Unequal-length slices pair only over `min(len_a, len_b)` = 4 (trailing element ignored).
    let base_longer = vec![a.clone(), a.clone(), b.clone(), b.clone(), a.clone()];
    assert!((super::paired_win_delta_se(&base_longer, &one_flip) - 0.25).abs() < 1e-6);

    // 4 discordant pairs out of 4 -> sqrt(4) / 4 = 0.5
    let all_flip = vec![b.clone(), b.clone(), a.clone(), a.clone()];
    assert!((super::paired_win_delta_se(&base, &all_flip) - 0.5).abs() < 1e-6);
    assert_eq!(super::paired_win_delta_se(&[], &[]), 0.0);
}

#[test]
fn dr_ae_sf_knees_separate_wave6_percentiles_without_saturation() {
    let rnd = summary_fixture("rnd", 0.02, 0.22);
    let grd = summary_fixture("grd", 0.16, 0.48);
    let clb = summary_fixture("clb32", 0.42, 0.68);

    let make_case = |cc: f32, q_cons: f32, p_ent: f64, w3: f64, min_p: f32, uniq: f32, wr: f32| {
        let mut s = summary_fixture("exp128", wr, 0.85);
        s.charm_cmd_pick_rate = cc;
        s.unique_coord_ratio = uniq;
        s.min_power_pick_rate = min_p;
        s.mode_metrics
            .insert("avg_q_consequence".into(), f64::from(q_cons));
        s.mode_metrics.insert("power_entropy_norm".into(), p_ent);
        s.mode_metrics.insert("worst3_power_pick_rate".into(), w3);
        s
    };

    // Wave-6 empirical exp128 p10 / p50 / p90 profiles from LL Science audit (N=1,595).
    let p10_exp = make_case(0.656, 0.070, 0.969, 0.241, 0.161, 0.712, 0.45);
    let p50_exp = make_case(0.580, 0.152, 0.977, 0.269, 0.200, 0.798, 0.62);
    let p90_exp = make_case(0.492, 0.197, 0.990, 0.311, 0.247, 0.881, 0.76);
    let p10_orc = summary_fixture("orc128", 0.65, 0.85);
    let p50_orc = summary_fixture("orc128", 0.82, 0.90);
    let p90_orc = summary_fixture("orc128", 0.94, 0.96);

    let s10 = super::compute_solo_score(&rnd, &grd, &clb, Some(&p10_exp), Some(&p10_orc), &[]);
    let s50 = super::compute_solo_score(&rnd, &grd, &clb, Some(&p50_exp), Some(&p50_orc), &[]);
    let s90 = super::compute_solo_score(&rnd, &grd, &clb, Some(&p90_exp), Some(&p90_orc), &[]);

    for s in [&s10, &s50, &s90] {
        assert!((0.0..=100.0).contains(&s.dr), "DR out of bounds: {}", s.dr);
        assert!((0.0..=100.0).contains(&s.ae), "AE out of bounds: {}", s.ae);
        assert!((0.0..=100.0).contains(&s.sf), "SF out of bounds: {}", s.sf);
    }
    assert!(
        s10.dr < s50.dr && s50.dr < s90.dr && s90.dr < 98.0,
        "expected unsat monotone DR across p10/p50/p90: {:.1} < {:.1} < {:.1}",
        s10.dr,
        s50.dr,
        s90.dr
    );
    assert!(
        s10.ae < s50.ae && s50.ae < s90.ae && s90.ae < 98.0,
        "expected unsat monotone AE across p10/p50/p90: {:.1} < {:.1} < {:.1}",
        s10.ae,
        s50.ae,
        s90.ae
    );
    // Softened SF keeps clear solvability separation while compressing the 0.65..0.94 spread below ~30 pts.
    let sf_spread = s90.sf - s10.sf;
    assert!(
        s10.sf < s50.sf && s50.sf < s90.sf && sf_spread < 32.0,
        "expected softer monotone SF spread <32: {:.1} < {:.1} < {:.1} (spread={sf_spread:.1})",
        s10.sf,
        s50.sf,
        s90.sf
    );
    // Pure-luck oracle gap (orc=0.95, exp=0.35 -> gap=0.60) still loses cleanly vs skilled (exp=0.75).
    let lucky_exp = make_case(0.50, 0.15, 0.98, 0.28, 0.22, 0.80, 0.35);
    let skilled_exp = make_case(0.50, 0.15, 0.98, 0.28, 0.22, 0.80, 0.75);
    let hi_orc = summary_fixture("orc128", 0.95, 0.97);
    let s_lucky = super::compute_solo_score(&rnd, &grd, &clb, Some(&lucky_exp), Some(&hi_orc), &[]);
    let s_skill =
        super::compute_solo_score(&rnd, &grd, &clb, Some(&skilled_exp), Some(&hi_orc), &[]);
    assert!(
        s_skill.sf > s_lucky.sf + 20.0,
        "expected skilled SF ({:.1}) > lucky SF ({:.1}) + 20",
        s_skill.sf,
        s_lucky.sf
    );
}

#[test]
fn mn_mean_max_blend_preserves_single_identity_and_avoids_rare_event_dilution() {
    let rnd = summary_fixture("rnd", 0.02, 0.22);
    let grd = summary_fixture("grd", 0.16, 0.48);
    let clb = summary_fixture("clb32", 0.42, 0.68);
    let exp = summary_fixture("exp128", 0.72, 0.85);
    let orc = summary_fixture("orc128", 0.88, 0.94);

    let core = super::SoloAblationSignal {
        kind: "no-synergy".into(),
        win_delta: 0.60,
        win_delta_se: 0.18,
        prog_delta: 0.17,
        play_card_jsd: 0.20,
    };
    let rare = super::SoloAblationSignal {
        kind: "no-collision".into(),
        win_delta: 0.10,
        win_delta_se: 0.10,
        prog_delta: 0.03,
        play_card_jsd: 0.002,
    };
    let dead = super::SoloAblationSignal {
        kind: "dead-toggle".into(),
        win_delta: 0.0,
        win_delta_se: 0.0,
        prog_delta: 0.0,
        play_card_jsd: 0.0,
    };
    let mn_of = |sigs: &[super::SoloAblationSignal]| {
        super::compute_solo_score(&rnd, &grd, &clb, Some(&exp), Some(&orc), sigs).mn
    };
    let s_core = mn_of(std::slice::from_ref(&core));
    let s_core_rare = mn_of(&[core.clone(), rare]);
    let s_core_dead = mn_of(&[core, dead]);
    assert!(
        s_core > 80.0,
        "expected strong core MN >80, got {s_core:.2}"
    );
    // Rare event still applies moderate drag without halving MN (flat mean would drop below ~55).
    assert!(
        s_core_rare > 65.0 && s_core_rare < s_core,
        "expected rare rule to preserve core MN >65 without free pass: {s_core_rare:.2} vs {s_core:.2}"
    );
    // Dead zero-effect bloat still pays clear penalty (~25% of core MN).
    assert!(
        s_core_dead < s_core - 18.0,
        "expected dead rule bloat penalty >18 pts: {s_core_dead:.2} vs {s_core:.2}"
    );
}
