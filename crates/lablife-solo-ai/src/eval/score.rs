use crate::agents::SoloAgentTier;
use crate::eval::{SoloEvalSummary, SoloGameResult};
use lablife_rules::types::Power;
use lablife_solo::config::SoloConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Measured paired CRN ablation impact for one rule ablation (e.g., `dead-cc`, `no-erosion`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoloAblationSignal {
    pub kind: String,
    pub win_delta: f32,
    /// Paired `McNemar` standard error of `win_delta` (`sqrt(discordant_count / n^2)`).
    pub win_delta_se: f32,
    pub prog_delta: f32,
    pub play_card_jsd: f32,
}

/// Computes the conservative paired `McNemar` standard error of `base_win_rate - ablated_win_rate`
/// from matched seed-ordered game results (`sqrt(discordant_count / n^2)`).
#[must_use]
pub fn paired_win_delta_se(base: &[SoloGameResult], ablated: &[SoloGameResult]) -> f32 {
    let n = base.len().min(ablated.len());
    if n == 0 {
        return 0.0;
    }
    let mut discordant = 0usize;
    for (b, a) in base.iter().zip(ablated.iter()) {
        if b.won != a.won {
            discordant += 1;
        }
    }
    if discordant == 0 {
        0.0
    } else {
        ((discordant as f32).sqrt() / n as f32).max(0.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoloScoreBreakdown {
    pub total: f32,
    pub sk: f32,
    pub dr: f32,
    pub tn: f32,
    pub ae: f32,
    pub sf: f32,
    pub mn: f32,
    pub pass_phase0: bool,
    pub notes: String,
}

pub fn summarize_results(
    cfg: &SoloConfig,
    tier: SoloAgentTier,
    results: &[SoloGameResult],
) -> SoloEvalSummary {
    let n = results.len().max(1) as f32;
    let mut win_cnt = 0u32;
    let mut turns_sum = 0.0f32;
    let mut prog_sum = 0.0f32;
    let mut zero_sum = 0.0f32;
    let mut rotary_sum = 0.0f32;
    let mut stall_sum = 0.0f32;
    let mut total_scoring_entries = 0u32;
    let mut total_unique_coords = 0u32;
    let mut cc_off = 0u32;
    let mut cc_pick = 0u32;
    let mut sanc_sum = 0u32;
    let mut clutch_cnt = 0u32;
    let mut wd_sum = 0.0f32;
    let mut q_gap_sum = 0.0f32;
    let mut noprog_sum = 0.0f32;
    let mut defeat_reasons = BTreeMap::new();
    let mut power_offered = [0u32; 16];
    let mut power_picked = [0u32; 16];
    let mut mode_sums: BTreeMap<String, f64> = BTreeMap::new();

    for r in results {
        if r.won {
            win_cnt += 1;
        }
        if let Some(ref dr) = r.defeat_reason {
            *defeat_reasons.entry(dr.clone()).or_insert(0) += 1;
        }
        turns_sum += r.turns as f32;
        prog_sum += r.progress_norm;
        zero_sum += r.zero_exit_rate;
        rotary_sum += r.pure_rotary_rate;
        stall_sum += r.stall_rotary_rate;
        total_scoring_entries += r.scoring_entries;
        total_unique_coords += r.unique_scored_coords_cnt;
        cc_off += r.charm_cmd_offered;
        cc_pick += r.charm_cmd_picked;
        sanc_sum += r.sanctuary_uses;
        if r.clutch {
            clutch_cnt += 1;
        }
        wd_sum += r.walking_dead_frac;
        q_gap_sum += r.avg_q_gap;
        noprog_sum += r.max_no_progress_streak as f32;
        for i in 0..16 {
            power_offered[i] += r.power_offered[i];
            power_picked[i] += r.power_picked[i];
        }
        for (k, v) in &r.mode_metrics {
            *mode_sums.entry(k.clone()).or_insert(0.0) += *v;
        }
    }

    let mut mode_metrics: BTreeMap<String, f64> = mode_sums
        .into_iter()
        .map(|(k, v)| (k, v / f64::from(n)))
        .collect();

    // Aggregate repeat-scoring ratio (never penalizes 0-score games for "0 unique coords"!).
    let unique_coord_ratio = if total_scoring_entries <= 1 {
        1.0
    } else {
        (total_unique_coords as f32 / total_scoring_entries as f32).clamp(0.0, 1.0)
    };

    // Normalized Shannon entropy across expected live powers (14 for DeadCC/Strip91, else 16)
    // + min pick rate + worst-3 conditional pick rates (Audit Loop 2 L2!).
    let cc_disabled = matches!(
        cfg.common.charm_command,
        lablife_solo::config::CharmCommandTreatment::DeadCharmCommand
            | lablife_solo::config::CharmCommandTreatment::StripDeck91
    );
    let expected_live: u32 = if cc_disabled { 14 } else { 16 };
    let mut min_rate = 1.0f32;
    let mut live_rates: Vec<f32> = Vec::with_capacity(16);
    let total_picks: u32 = power_picked.iter().sum();
    let mut shannon = 0.0f64;
    for i in 0..16 {
        let is_cc = i == Power::Charm.index() || i == Power::Command.index();
        let is_expected_live = !(cc_disabled && is_cc);
        if is_expected_live {
            if power_offered[i] > 0 {
                let r = power_picked[i] as f32 / power_offered[i] as f32;
                min_rate = min_rate.min(r);
                live_rates.push(r);
            } else if results.len() >= 16 {
                min_rate = 0.0;
                live_rates.push(0.0);
            }
        }
        if power_picked[i] > 0 && total_picks > 0 {
            let p = f64::from(power_picked[i]) / f64::from(total_picks);
            shannon -= p * p.ln();
        }
    }
    if live_rates.is_empty() {
        min_rate = 0.0;
    }
    live_rates.sort_by(f32::total_cmp);
    let worst3_avg = if live_rates.is_empty() {
        0.0
    } else {
        let k3 = live_rates.len().min(3);
        live_rates[..k3].iter().copied().sum::<f32>() / k3 as f32
    };
    let power_entropy_norm = (shannon / f64::from(expected_live).ln()).clamp(0.0, 1.0);
    mode_metrics.insert("power_entropy_norm".into(), power_entropy_norm);
    mode_metrics.insert("worst3_power_pick_rate".into(), f64::from(worst3_avg));
    let def_idx = Power::KnowHow.index();
    let def_pick_rate = if power_offered[def_idx] > 0 {
        f64::from(power_picked[def_idx]) / f64::from(power_offered[def_idx])
    } else {
        0.0
    };
    let def_metric_key = match cfg.common.defense_slot {
        lablife_solo::config::DefenseSlot::Sanctuary => "sanctuary_pick_rate",
        lablife_solo::config::DefenseSlot::KnowHow => "know_how_pick_rate",
    };
    mode_metrics.insert(def_metric_key.into(), def_pick_rate);

    SoloEvalSummary {
        config_id: cfg.config_id(),
        archetype: cfg.archetype.key().to_string(),
        label: cfg.label.clone(),
        agent_tier: tier.as_str().to_string(),
        num_games: results.len() as u32,
        win_rate: win_cnt as f32 / n,
        avg_turns: turns_sum / n,
        avg_progress_norm: prog_sum / n,
        zero_exit_rate: zero_sum / n,
        pure_rotary_rate: rotary_sum / n,
        stall_rotary_rate: stall_sum / n,
        unique_coord_ratio,
        charm_cmd_pick_rate: if cc_off > 0 {
            cc_pick as f32 / cc_off as f32
        } else {
            0.0
        },
        charm_cmd_offer_rate: cc_off as f32 / n,
        sanctuary_use_rate: sanc_sum as f32 / n,
        clutch_rate: clutch_cnt as f32 / n,
        walking_dead_frac: wd_sum / n,
        avg_q_gap: q_gap_sum / n,
        avg_max_no_progress: noprog_sum / n,
        min_power_pick_rate: min_rate,
        defeat_reasons,
        power_offered,
        power_picked,
        mode_metrics,
    }
}

fn compute_sk_base(
    rnd: &SoloEvalSummary,
    grd: &SoloEvalSummary,
    clb: &SoloEvalSummary,
    solv_win_rate: f32,
) -> (f32, f32, f32) {
    let solv_gate = (solv_win_rate / 0.35).clamp(0.0, 1.0);
    let rnd_ok = (1.0 - (rnd.win_rate / 0.15).clamp(0.0, 1.0)) * 25.0 * solv_gate;
    let grd_lift = ((grd.win_rate - rnd.win_rate) / 0.20).clamp(0.0, 1.0) * 10.0
        + ((grd.avg_progress_norm - rnd.avg_progress_norm) / 0.20).clamp(0.0, 1.0) * 10.0;
    let clb_lift = ((clb.win_rate - grd.win_rate) / 0.25).clamp(0.0, 1.0) * 15.0
        + ((clb.avg_progress_norm - grd.avg_progress_norm) / 0.15).clamp(0.0, 1.0) * 5.0;
    (rnd_ok, grd_lift, clb_lift)
}

fn compute_dr_pillar(best: &SoloEvalSummary) -> f32 {
    let cc = best.charm_cmd_pick_rate;
    let cc_score = if (0.28..=0.72).contains(&cc) {
        35.0
    } else {
        (1.0 - ((cc - 0.50).abs() - 0.22).max(0.0) / 0.30).clamp(0.0, 1.0) * 35.0
    };
    let q_cons = best
        .mode_metrics
        .get("avg_q_consequence")
        .copied()
        .unwrap_or(f64::from(best.avg_q_gap)) as f32;
    let cons_score = (q_cons / 0.18).clamp(0.0, 1.0) * 23.0;
    // Healthy Q_gap band [0.02, 0.22] rewards real tactical stakes without trivial autopilot blowouts.
    let gap_score = if (0.02..=0.22).contains(&best.avg_q_gap) {
        12.0
    } else if best.avg_q_gap < 0.02 {
        (best.avg_q_gap / 0.02).clamp(0.0, 1.0) * 12.0
    } else {
        (1.0 - ((best.avg_q_gap - 0.22) / 0.35).clamp(0.0, 1.0)) * 12.0
    };
    let p_ent = best
        .mode_metrics
        .get("power_entropy_norm")
        .copied()
        .unwrap_or(0.0) as f32;
    let div_score = ((p_ent - 0.55) / 0.35).clamp(0.0, 1.0) * 20.0
        + (best.min_power_pick_rate / 0.20).clamp(0.0, 1.0) * 10.0;
    (cc_score + cons_score + gap_score + div_score).clamp(0.0, 100.0)
}

fn compute_tn_common(best: &SoloEvalSummary) -> f32 {
    let turn_score = if (11.0..=22.0).contains(&best.avg_turns) {
        15.0
    } else {
        (1.0 - ((best.avg_turns - 16.5).abs() - 5.5).max(0.0) / 14.0).clamp(0.0, 1.0) * 15.0
    };
    let hopeless_score = (1.0 - (best.walking_dead_frac / 0.25).clamp(0.0, 1.0)) * 12.0;
    let vlap = best
        .mode_metrics
        .get("victory_lap_frac")
        .copied()
        .unwrap_or(0.0) as f32;
    let victory_lap_score = (1.0 - (vlap / 0.20).clamp(0.0, 1.0)) * 8.0;
    let live_finish = best
        .mode_metrics
        .get("live_finish_rate")
        .copied()
        .unwrap_or(0.0) as f32;
    let drama_score = (live_finish / 0.45).clamp(0.0, 1.0) * 5.0
        + (best.clutch_rate / 0.25).clamp(0.0, 1.0) * 5.0;
    turn_score + hopeless_score + victory_lap_score + drama_score
}

fn compute_ae_pillar(best: &SoloEvalSummary) -> f32 {
    let uniq_score = (best.unique_coord_ratio / 0.65).clamp(0.0, 1.0) * 40.0;
    let stall_rot_score = (1.0 - (best.stall_rotary_rate / 0.08).clamp(0.0, 1.0)) * 25.0;
    let raw_rot_hinge =
        (1.0 - ((best.pure_rotary_rate - 0.28).max(0.0) / 0.18).clamp(0.0, 1.0)) * 15.0;
    let noprog_score = (1.0 - (best.avg_max_no_progress / 8.0).clamp(0.0, 1.0)) * 20.0;
    (uniq_score + stall_rot_score + raw_rot_hinge + noprog_score).clamp(0.0, 100.0)
}

/// Stage A (`Screen`) solo score over `(Rnd, Grd, Clb32)` only — omits weak 0-sim `Pol` and
/// drops the `[55%, 85%]` expert-band win-rate penalty so `Clb32` is scored strictly on the
/// `[22%, 55%]` human accessibility band (55 pts in `TN`), renormalized over the 4 measured
/// pillars (`(0.25*SK + 0.20*DR + 0.20*TN + 0.15*AE) / 0.80`) with `SF = 0.0, MN = 0.0`.
#[must_use]
pub fn compute_solo_screen_score(
    rnd: &SoloEvalSummary,
    grd: &SoloEvalSummary,
    clb: &SoloEvalSummary,
) -> SoloScoreBreakdown {
    let (rnd_ok, grd_lift, clb_lift) = compute_sk_base(rnd, grd, clb, clb.win_rate);
    let sk = ((rnd_ok + grd_lift + clb_lift) * (100.0 / 65.0)).clamp(0.0, 100.0);
    let dr = compute_dr_pillar(clb);
    let cw = clb.win_rate;
    let club_access_55 = if (0.22..=0.55).contains(&cw) {
        55.0
    } else {
        (1.0 - ((cw - 0.385).abs() - 0.165).max(0.0) / 0.30).clamp(0.0, 1.0) * 55.0
    };
    let tn = (club_access_55 + compute_tn_common(clb)).clamp(0.0, 100.0);
    let ae = compute_ae_pillar(clb);
    let total = (0.25 * sk + 0.20 * dr + 0.20 * tn + 0.15 * ae) / 0.80;
    let pass_phase0 = clb.avg_progress_norm > 0.35
        && clb.stall_rotary_rate <= 0.08
        && clb.win_rate >= 0.20
        && rnd.win_rate <= 0.18;

    SoloScoreBreakdown {
        total,
        sk,
        dr,
        tn,
        ae,
        sf: 0.0,
        mn: 0.0,
        pass_phase0,
        notes: "v2-screen: 4-pillar(SK+DR+TN[clb32-only]+AE)/0.80 [no pol; SF/MN pending]".into(),
    }
}

/// Audited `SoloScore` v2 in `[0, 100]` (`SK=25%, DR=20%, TN=20%, AE=15%, SF=10%, MN=10%`):
/// - `SK`: solvability-gated `rnd_ok`, upgraded 1-turn macro `Greedy`, 35% weight on `Clb32 -> Exp/AZ`,
///   and penalty for negative inversions.
/// - `DR`: `Q_best - Q_median` consequence + healthy `Q_gap` + 16-power Shannon entropy + `Charm/Command` band.
/// - `TN`: dual accessibility (`W_clb32 in [22%, 58%]`) + mastery (`W_best in [50%, 85%]`) +
///   non-tautological `clutch_rate` + true `hopeless_frac (< 5% p_win)` ONLY.
/// - `AE`: aggregate repeat-scoring ratio (zero penalty on 0-score losses) + true `stall_rotary_rate <= 8%`.
/// - `SF`: matched-budget paired CRN Oracle (`Orc128` vs `Exp128`, or `AZ_orc` vs `AZ`) — zero compute confound!
/// - `MN`: mean causal significance across ALL tested ablations (no 50.0 free pass when un-ablated!).
pub fn compute_solo_score(
    rnd: &SoloEvalSummary,
    grd: &SoloEvalSummary,
    clb: &SoloEvalSummary,
    exp: Option<&SoloEvalSummary>,
    orc: Option<&SoloEvalSummary>,
    ablations: &[SoloAblationSignal],
) -> SoloScoreBreakdown {
    let best = exp.unwrap_or(clb);

    // SK (25%): solvability-gated random floor + monotonic progression across all tiers.
    let (rnd_ok, grd_lift, clb_lift) = compute_sk_base(rnd, grd, clb, best.win_rate);
    let sk = if let Some(e) = exp {
        let exp_lift = ((e.win_rate - clb.win_rate) / 0.22).clamp(0.0, 1.0) * 28.0
            + ((e.avg_progress_norm - clb.avg_progress_norm) / 0.12).clamp(0.0, 1.0) * 7.0;
        let inv_pen = ((clb.win_rate - e.win_rate - 0.03).max(0.0) / 0.15).clamp(0.0, 1.0) * 20.0;
        (rnd_ok + grd_lift + clb_lift + exp_lift - inv_pen).clamp(0.0, 100.0)
    } else {
        ((rnd_ok + grd_lift + clb_lift) * (100.0 / 65.0)).clamp(0.0, 100.0)
    };

    // DR (20%): Charm/Command pick band + decision consequence (Q_best - Q_med) + 16-power entropy!
    let dr = compute_dr_pillar(best);

    // TN (20%): aligned 1P mastery [55%, 85%] + human accessibility [22%, 55%] + turns +
    // hopeless drag + explicit victory-lap penalty + true live-uncertainty finish + clutch!
    let w = best.win_rate;
    let w_score = if (0.55..=0.85).contains(&w) {
        30.0
    } else {
        (1.0 - ((w - 0.70).abs() - 0.15).max(0.0) / 0.40).clamp(0.0, 1.0) * 30.0
    };
    let cw = clb.win_rate;
    let club_access = if (0.22..=0.55).contains(&cw) {
        25.0
    } else {
        (1.0 - ((cw - 0.385).abs() - 0.165).max(0.0) / 0.30).clamp(0.0, 1.0) * 25.0
    };
    let tn = (w_score + club_access + compute_tn_common(best)).clamp(0.0, 100.0);

    // AE (15%): aggregate unique scored coords + true stall_rotary <= 8% + raw rotary hinge + streaks.
    let ae = compute_ae_pillar(best);

    // SF (10%): matched-budget Oracle solvability + blind-luck agency gap!
    let sf = if let Some(o) = orc {
        let solv = ((o.win_rate - 0.50) / 0.45).clamp(0.0, 1.0) * 65.0;
        let luck_gap = (o.win_rate - best.win_rate).max(0.0);
        let agency = (1.0 - ((luck_gap - 0.22).max(0.0) / 0.30).clamp(0.0, 1.0)) * 35.0;
        (solv + agency).clamp(0.0, 100.0)
    } else {
        (best.win_rate * 50.0).clamp(0.0, 50.0)
    };

    // MN (10%): variance-stabilized Empirical-Bayes + smooth JSD causal impact across ALL tested
    // ablations (70% smooth non-saturating `PlayCard` JSD + 30% James-Stein shrunk `win_delta` and
    // continuous `prog_delta`). Eliminates the 0.12 binary cliff and 0.05 JSD saturation that caused
    // `r = 0.38` / `MAD = 7.66` across canonical vs. per-seed decks.
    let mn = if ablations.is_empty() {
        0.0
    } else {
        let sum_sig: f32 = ablations
            .iter()
            .map(|a| {
                let wd = a.win_delta;
                let wd_abs = wd.abs();
                let se = a.win_delta_se.max(0.0);
                let win_shrink = if wd_abs == 0.0 {
                    0.0
                } else if se <= 0.0 {
                    1.0
                } else {
                    (wd * wd) / (wd * wd + 2.0 * se * se)
                };
                let out_w = ((wd_abs * win_shrink) / 0.12).tanh();
                let out_p = (a.prog_delta.abs() / 0.06).tanh();
                let causal_jsd = 1.0 - (-a.play_card_jsd.max(0.0) / 0.10).exp();
                (0.70 * causal_jsd + 0.30 * (0.50 * out_w + 0.50 * out_p)) * 100.0
            })
            .sum();
        (sum_sig / ablations.len() as f32).clamp(0.0, 100.0)
    };

    let total = 0.25 * sk + 0.20 * dr + 0.20 * tn + 0.15 * ae + 0.10 * sf + 0.10 * mn;
    let pass_phase0 = best.avg_progress_norm > 0.35
        && best.stall_rotary_rate <= 0.08
        && clb.win_rate >= 0.20
        && rnd.win_rate <= 0.18;
    let notes = if orc.is_some() && !ablations.is_empty() {
        "v3-stabilized: SK(gated)+DR(Q_cons+entropy)+TN(dual-band+hopeless)+AE(agg)+SF(matched-orc)+MN(EB-JSD)".into()
    } else if !ablations.is_empty() {
        "v3-stabilized: SK+DR+TN+AE+MN(EB-JSD) [matched-oracle pending]".into()
    } else {
        "v3-stabilized: preliminary [ablations & matched-oracle pending]".into()
    };

    SoloScoreBreakdown {
        total,
        sk,
        dr,
        tn,
        ae,
        sf,
        mn,
        pass_phase0,
        notes,
    }
}

#[cfg(test)]
mod tests {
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
    }

    #[test]
    fn paired_win_delta_se_computes_exact_mcnemar_se() {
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

        // 4 discordant pairs out of 4 -> sqrt(4) / 4 = 0.5
        let all_flip = vec![b.clone(), b.clone(), a.clone(), a.clone()];
        assert!((super::paired_win_delta_se(&base, &all_flip) - 0.5).abs() < 1e-6);
        assert_eq!(super::paired_win_delta_se(&[], &[]), 0.0);
    }
}
