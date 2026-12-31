//! Pure Stage A (`Screen`) 4-pillar score reconstruction mirroring
//! `crates/lablife-solo-ai/src/eval/score.rs::compute_solo_screen_score` so `lablife-labd`
//! reconstructs paired `(Screen, High)` multi-fidelity observations without depending on
//! `lablife-solo-ai`.

use lablife_store::solo::SoloDatasetEvalRow;
use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub(super) struct ReconstructedScreenScore {
    pub total: f64,
    pub sk: f64,
    pub dr: f64,
    pub tn: f64,
    pub ae: f64,
}

fn mode_metric_f64(raw_json: &str, key: &str, fallback: f64) -> f64 {
    serde_json::from_str::<Value>(raw_json)
        .ok()
        .and_then(|v| v.get(key).and_then(Value::as_f64))
        .filter(|x| x.is_finite())
        .unwrap_or(fallback)
}

/// Computes the exact Stage A (`Screen`) 4-pillar score `(SK, DR, TN[clb32-only], AE) / 0.80`
/// from `(rnd, grd, clb32)` `solo_evaluations` rows.
#[must_use]
pub(super) fn compute_screen_score_from_rows(
    rnd: &SoloDatasetEvalRow,
    grd: &SoloDatasetEvalRow,
    clb: &SoloDatasetEvalRow,
) -> ReconstructedScreenScore {
    let solv_gate = (clb.win_rate / 0.35).clamp(0.0, 1.0);
    let rnd_ok = (1.0 - (rnd.win_rate / 0.15).clamp(0.0, 1.0)) * 25.0 * solv_gate;
    let grd_lift = ((grd.win_rate - rnd.win_rate) / 0.20).clamp(0.0, 1.0) * 10.0
        + ((grd.avg_progress_norm - rnd.avg_progress_norm) / 0.20).clamp(0.0, 1.0) * 10.0;
    let clb_lift = ((clb.win_rate - grd.win_rate) / 0.25).clamp(0.0, 1.0) * 15.0
        + ((clb.avg_progress_norm - grd.avg_progress_norm) / 0.15).clamp(0.0, 1.0) * 5.0;
    let sk = ((rnd_ok + grd_lift + clb_lift) * (100.0 / 65.0)).clamp(0.0, 100.0);

    // DR pillar (`v3.5-rebalanced` parity with `lablife-solo-ai/src/eval/score.rs`)
    let cc = clb.charm_cmd_pick_rate;
    let cc_score = if (0.42..=0.60).contains(&cc) {
        35.0
    } else {
        (1.0 - ((cc - 0.51).abs() - 0.09).max(0.0) / 0.25).clamp(0.0, 1.0) * 35.0
    };
    let q_cons = mode_metric_f64(&clb.mode_metrics_json, "avg_q_consequence", clb.avg_q_gap);
    let cons_score = (q_cons / 0.22).clamp(0.0, 1.0) * 23.0;
    let gap_score = if (0.02..=0.22).contains(&clb.avg_q_gap) {
        12.0
    } else if clb.avg_q_gap < 0.02 {
        (clb.avg_q_gap / 0.02).clamp(0.0, 1.0) * 12.0
    } else {
        (1.0 - ((clb.avg_q_gap - 0.22) / 0.35).clamp(0.0, 1.0)) * 12.0
    };
    let p_ent = mode_metric_f64(&clb.mode_metrics_json, "power_entropy_norm", 0.0);
    let worst3 = mode_metric_f64(
        &clb.mode_metrics_json,
        "worst3_power_pick_rate",
        clb.min_power_pick_rate,
    );
    let div_score = ((p_ent - 0.94) / 0.055).clamp(0.0, 1.0) * 12.0
        + ((worst3 - 0.20) / 0.14).clamp(0.0, 1.0) * 8.0
        + (clb.min_power_pick_rate / 0.28).clamp(0.0, 1.0) * 10.0;
    let dr = (cc_score + cons_score + gap_score + div_score).clamp(0.0, 100.0);

    // TN pillar (clb32-only accessibility band + common tension terms)
    let cw = clb.win_rate;
    let club_access_55 = if (0.22..=0.55).contains(&cw) {
        55.0
    } else {
        (1.0 - ((cw - 0.385).abs() - 0.165).max(0.0) / 0.30).clamp(0.0, 1.0) * 55.0
    };
    let turn_score = if (11.0..=22.0).contains(&clb.avg_turns) {
        15.0
    } else {
        (1.0 - ((clb.avg_turns - 16.5).abs() - 5.5).max(0.0) / 14.0).clamp(0.0, 1.0) * 15.0
    };
    let hopeless_score = (1.0 - (clb.walking_dead_frac / 0.25).clamp(0.0, 1.0)) * 12.0;
    let vlap = mode_metric_f64(&clb.mode_metrics_json, "victory_lap_frac", 0.0);
    let victory_lap_score = (1.0 - (vlap / 0.20).clamp(0.0, 1.0)) * 8.0;
    let live_finish = mode_metric_f64(&clb.mode_metrics_json, "live_finish_rate", 0.0);
    let drama_score =
        (live_finish / 0.45).clamp(0.0, 1.0) * 5.0 + (clb.clutch_rate / 0.25).clamp(0.0, 1.0) * 5.0;
    let tn = (club_access_55 + turn_score + hopeless_score + victory_lap_score + drama_score)
        .clamp(0.0, 100.0);

    // AE pillar (`v3.5-rebalanced` parity)
    let stall_rot = clb.stall_rotary_rate.unwrap_or(0.0);
    let uniq_score = ((clb.unique_coord_ratio - 0.55) / 0.35).clamp(0.0, 1.0) * 40.0;
    let stall_rot_score = (1.0 - (stall_rot / 0.08).clamp(0.0, 1.0)) * 25.0;
    let raw_rot_hinge =
        (1.0 - ((clb.pure_rotary_rate - 0.28).max(0.0) / 0.18).clamp(0.0, 1.0)) * 15.0;
    let noprog_score = (1.0 - (clb.avg_max_no_progress / 8.0).clamp(0.0, 1.0)) * 20.0;
    let ae = (uniq_score + stall_rot_score + raw_rot_hinge + noprog_score).clamp(0.0, 100.0);

    let total = (0.25 * sk + 0.20 * dr + 0.20 * tn + 0.15 * ae) / 0.80;
    ReconstructedScreenScore {
        total,
        sk,
        dr,
        tn,
        ae,
    }
}

#[cfg(test)]
mod tests {
    use super::compute_screen_score_from_rows;
    use lablife_store::solo::SoloDatasetEvalRow;

    fn row(
        tier: &str,
        win_rate: f64,
        prog: f64,
        cc: f64,
        uniq: f64,
        min_p: f64,
        metrics: &str,
    ) -> SoloDatasetEvalRow {
        SoloDatasetEvalRow {
            config_id: "cfg".into(),
            agent_tier: tier.into(),
            num_games: 32,
            win_rate,
            avg_turns: 16.0,
            avg_progress_norm: prog,
            zero_exit_rate: 0.0,
            pure_rotary_rate: 0.20,
            stall_rotary_rate: Some(0.02),
            unique_coord_ratio: uniq,
            charm_cmd_pick_rate: cc,
            charm_cmd_offer_rate: 2.0,
            sanctuary_use_rate: 0.3,
            clutch_rate: 0.22,
            walking_dead_frac: 0.06,
            avg_q_gap: 0.11,
            avg_max_no_progress: 3.0,
            min_power_pick_rate: min_p,
            defeat_reasons_json: "{}".into(),
            power_offered_json: "[]".into(),
            power_picked_json: "[]".into(),
            mode_metrics_json: metrics.into(),
        }
    }

    #[test]
    fn screen_score_matches_v35_rebalanced_formula_and_worst3_fallback() {
        let rnd = row("rnd", 0.02, 0.22, 0.50, 0.80, 0.20, "{}");
        let grd = row("grd", 0.16, 0.48, 0.50, 0.80, 0.20, "{}");
        let metrics = r#"{"avg_q_consequence":0.154,"power_entropy_norm":0.977,"worst3_power_pick_rate":0.27,"victory_lap_frac":0.04,"live_finish_rate":0.38}"#;
        let clb = row("clb32", 0.42, 0.68, 0.51, 0.798, 0.20, metrics);
        let got = compute_screen_score_from_rows(&rnd, &grd, &clb);

        // Expected DR: cc=35 + q_cons=(0.154/0.22)*23=16.1 + gap=12 + ent=((0.977-0.94)/0.055)*12 + w3=((0.27-0.20)/0.14)*8 + min_p=(0.20/0.28)*10
        let exp_dr = 35.0
            + (0.154 / 0.22) * 23.0
            + 12.0
            + ((0.977 - 0.94) / 0.055) * 12.0
            + ((0.27 - 0.20) / 0.14) * 8.0
            + (0.20 / 0.28) * 10.0;
        let exp_ae = ((0.798 - 0.55) / 0.35) * 40.0 + (1.0 - 0.02 / 0.08) * 25.0 + 15.0 + 12.5;
        assert!((got.dr - exp_dr).abs() < 1e-9, "DR {} vs {exp_dr}", got.dr);
        assert!((got.ae - exp_ae).abs() < 1e-9, "AE {} vs {exp_ae}", got.ae);
        assert!(
            got.dr < 85.0,
            "v3.5 Stage A DR must not saturate near 95+: {}",
            got.dr
        );

        // Fallback when `worst3_power_pick_rate` is absent must use `min_power_pick_rate` (0.27 -> identical DR).
        let no_w3 = r#"{"avg_q_consequence":0.154,"power_entropy_norm":0.977,"victory_lap_frac":0.04,"live_finish_rate":0.38}"#;
        let clb_fb = row("clb32", 0.42, 0.68, 0.51, 0.798, 0.27, no_w3);
        let fb = compute_screen_score_from_rows(&rnd, &grd, &clb_fb);
        let exp_fb_dr = exp_dr + ((0.27 - 0.20) / 0.28) * 10.0;
        assert!((fb.dr - exp_fb_dr).abs() < 1e-9);
    }
}
