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
    mode_metrics.insert("power_entropy_norm".into(), 0.85);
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
