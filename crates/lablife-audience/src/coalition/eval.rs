use super::poll::predict_bgg_player_count_poll;
use super::profile::{
    compute_deduction_and_teach_diagnostics, translate_telemetry_to_design_profile,
};
use super::{
    AggregateAudienceMetrics, AvatarCohortDeck, BggPlayerCountPollRow, CohortEvalSummary,
    GameDesignProfile, PlayerCountTelemetrySlice, RankedAudienceResult, TriggeredBounceGate,
    round1, round4,
};
use crate::overhead::{RULE_CLUTTER_BETA, RUNTIME_BASELINE_CLUTTER_RATE};
use lablife_core::RulesetSpec;
use rayon::prelude::*;

const ORDINAL_BGG_CENTERS: [f64; 5] = [3.6, 5.3, 6.6, 7.6, 8.7];

fn score_cohort_system1(
    cohort_id: &str,
    p: &GameDesignProfile,
    rule_clutter_incidence: f64,
) -> (f64, Vec<TriggeredBounceGate>, f64, f64) {
    let w = p.weight;
    // Uniform empirical `ruleClutterBeta` (-0.3834, 1.0x) applied across every cohort (mean
    // multiplier = 1.0), eliminating the legacy `teach_min <= 5.4` dead-zone and preventing
    // complexity clutter from leaking into positive C1/C4 weight slopes.
    let clutter_delta = rule_clutter_incidence.clamp(0.0, 1.0) - RUNTIME_BASELINE_CLUTTER_RATE;
    let mut triggered: Vec<TriggeredBounceGate> = Vec::new();
    let mut u = 6.02
        + 0.5 * p.craft_visual_presence
        + 0.48 * p.agency_control
        + 0.18 * p.ergonomic_legibility
        - 0.65 * p.stall_ap_lockout_risk
        - 0.9 * p.fomo_withheld_risk
        - 0.5 * p.arbitrary_chaos_risk
        + RULE_CLUTTER_BETA * clutter_delta;
    let mut top_pull = 0.35 + 0.25 * p.craft_visual_presence;
    let self_select_out;

    match cohort_id {
        "C1_combinatorial_power_tacticians" => {
            u += 0.8 * p.multi_use_card_combo
                + 0.3 * p.direct_conflict_teeth
                + 0.32 * ((w - 1.6) / 1.2).clamp(0.0, 1.0)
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
            self_select_out = (0.15 + 0.5 * p.peaceful_cozy_signal - 0.25 * p.multi_use_card_combo)
                .clamp(0.04, 0.85);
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
            self_select_out = (0.12 + 0.55 * p.peaceful_cozy_signal
                - 0.2 * p.direct_conflict_teeth)
                .clamp(0.03, 0.85);
        }
        "C4_design_spatial_strategists" => {
            u += 0.5 * p.craft_visual_presence
                + 0.25 * p.peaceful_cozy_signal
                + 0.2 * ((w - 1.55) / 1.0).clamp(0.0, 1.0)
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
            self_select_out =
                (0.18 + 0.45 * (1.0 - p.craft_visual_presence) + 0.25 * p.arbitrary_chaos_risk)
                    .clamp(0.05, 0.88);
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
            self_select_out = (0.14 + 0.6 * p.sterile_nameless_abstract
                - 0.2 * p.character_satire_warmth)
                .clamp(0.04, 0.9);
        }
        "C5_chaos_allergic_euro_purists" => {
            u += 0.42 * p.craft_visual_presence
                + 0.35 * p.peaceful_cozy_signal
                + 0.22 * p.agency_control
                - 0.62 * p.direct_conflict_teeth
                - 0.38 * p.living_spatial_map;
            let teeth_trig = ((p.direct_conflict_teeth - 0.28) / 0.20).clamp(0.0, 1.0);
            let chaos_trig = ((p.arbitrary_chaos_risk - 0.16) / 0.15).clamp(0.0, 1.0);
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
            self_select_out = (0.15 + 0.78 * interactive_sharpness * p.honest_expectation_framing
                - 0.35 * p.peaceful_cozy_signal)
                .clamp(0.05, 0.94);
            top_pull = (0.45 * p.craft_visual_presence + 0.35 * p.peaceful_cozy_signal
                - 0.55 * interactive_sharpness * p.honest_expectation_framing)
                .clamp(0.03, 0.9);
        }
        _ => {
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
            let complexity_or_conflict = ((w - 1.75) / 0.9)
                .clamp(0.0, 1.0)
                .max(p.direct_conflict_teeth);
            self_select_out = (0.12 + 0.8 * complexity_or_conflict * p.honest_expectation_framing
                - 0.35 * p.peaceful_cozy_signal)
                .clamp(0.04, 0.95);
            top_pull = (0.45 * p.peaceful_cozy_signal + 0.3 * p.brisk_pacing
                - 0.55 * complexity_or_conflict * p.honest_expectation_framing)
                .clamp(0.03, 0.9);
        }
    }

    (
        u.clamp(2.0, 9.2),
        triggered,
        round4(top_pull.clamp(0.03, 0.95)),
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
    pub ruleset: &'a RulesetSpec,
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
            let (sr, gates, pull, self_out) =
                score_cohort_system1(&card.cohort_id, &profile, diag.rule_clutter_incidence);
            let active_adoption = (1.0 - self_out) * (0.45 + 0.55 * pull);
            (card, sr, gates, pull, card.weight * active_adoption)
        })
        .collect();
    let total_buyer_w: f64 = s1_rows.iter().map(|x| x.4).sum();

    let cohort_results: Vec<CohortEvalSummary> = s1_rows
        .into_iter()
        .map(|(card, sr, gates, pull, buyer_w)| {
            let mut w_sum = 0.0;
            let mut ssr_num = 0.0;
            for &center in &ORDINAL_BGG_CENTERS {
                let d = (sr - center) / 0.85;
                let w = (-0.5 * d * d).exp();
                w_sum += w;
                ssr_num += w * center;
            }
            let ssr_expected = if w_sum > 0.0 { ssr_num / w_sum } else { sr };
            let expected_bgg = round4((0.92 * sr + 0.08 * ssr_expected).clamp(2.0, 9.2));
            let pct_bounce = round4(
                ((1.0 / (1.0 + (1.45 * (expected_bgg - 5.55)).exp())) * 100.0).clamp(0.5, 95.0),
            );
            let pct_delight = round4(
                ((1.0 / (1.0 + (-1.55 * (expected_bgg - 7.45)).exp())) * 100.0).clamp(0.5, 95.0),
            );
            let ambush_mismatch = (1.0 - profile.honest_expectation_framing) * (pct_bounce / 100.0);
            let predicted_churn = round4(
                (0.004
                    + 0.065 * (pct_bounce / 100.0)
                    + 0.028 * profile.stall_ap_lockout_risk
                    + 0.03 * profile.fomo_withheld_risk
                    + 0.025 * ambush_mismatch)
                    .clamp(0.003, 0.12),
            );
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
            * (0.7 + 0.3 * f64::midpoint(poll_approval(4), poll_approval(5))),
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
        let prefix: String = cr.cohort_id.chars().take(2).collect();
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

/// Exact 4-objective Pareto frontier check (maximizing `core_bgg`, `addr_bgg`, `buyer_bgg`
/// and minimizing `churn_pct`) in `O(N log N + N * F)` time, preserving exact tie semantics
/// where identical 4-tuples are equally non-dominated.
fn compute_4d_pareto_flags(points: &[(f64, f64, f64, f64)]) -> Vec<bool> {
    let n = points.len();
    let mut flags = vec![false; n];
    if n == 0 {
        return flags;
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_unstable_by(|&ia, &ib| {
        let a = points[ia];
        let b = points[ib];
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| a.3.total_cmp(&b.3))
    });

    let mut frontier: Vec<(f64, f64, f64, f64)> = Vec::new();
    for idx in order {
        let c = points[idx];
        if frontier.last() == Some(&c) {
            flags[idx] = true;
            continue;
        }
        let dominated = frontier.iter().any(|&o| {
            o.0 >= c.0
                && o.1 >= c.1
                && o.2 >= c.2
                && o.3 <= c.3
                && (o.0 > c.0 || o.1 > c.1 || o.2 > c.2 || o.3 < c.3)
        });
        if !dominated {
            flags[idx] = true;
            frontier.push(c);
        }
    }
    flags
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

    let points: Vec<(f64, f64, f64, f64)> = evaluated
        .iter()
        .map(|c| (c.core_bgg, c.addr_bgg, c.buyer_bgg, c.churn_pct))
        .collect();
    let pareto_flags = compute_4d_pareto_flags(&points);

    for (item, is_p) in evaluated.iter_mut().zip(pareto_flags) {
        item.pareto_audience = is_p;
    }
    evaluated.sort_by(|a, b| b.coalition.total_cmp(&a.coalition));
    evaluated
}

#[cfg(test)]
mod tests {
    use super::compute_4d_pareto_flags;

    fn naive_4d_pareto_flags(points: &[(f64, f64, f64, f64)]) -> Vec<bool> {
        (0..points.len())
            .map(|idx| {
                let c = points[idx];
                !points.iter().enumerate().any(|(jdx, &o)| {
                    if idx == jdx {
                        return false;
                    }
                    let ge_all = o.0 >= c.0 && o.1 >= c.1 && o.2 >= c.2 && o.3 <= c.3;
                    let gt_one = o.0 > c.0 || o.1 > c.1 || o.2 > c.2 || o.3 < c.3;
                    ge_all && gt_one
                })
            })
            .collect()
    }

    #[test]
    fn fast_4d_pareto_matches_naive_on_random_and_tied_tuples() {
        let mut rng: u64 = 0x5eed_cafe_1234_5678;
        let mut next_u32 = || -> u32 {
            rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (rng >> 32) as u32
        };

        // 1. Dense random points + explicit duplicate/partial ties
        let mut pts = Vec::with_capacity(600);
        for _ in 0..450 {
            let a = f64::from(next_u32() % 25) * 0.1 + 6.0;
            let b = f64::from(next_u32() % 25) * 0.1 + 6.0;
            let c = f64::from(next_u32() % 25) * 0.1 + 6.0;
            let d = f64::from(next_u32() % 25) * 0.2 + 0.5;
            pts.push((a, b, c, d));
        }
        // Inject exact ties for both frontier and dominated points
        for i in 0..50 {
            pts.push(pts[i]);
            pts.push(pts[i]);
        }
        pts.extend_from_slice(&[
            (8.5, 8.5, 8.5, 0.5),
            (8.5, 8.5, 8.5, 0.5),
            (8.5, 8.5, 8.5, 0.6),
            (8.4, 8.6, 8.5, 0.5),
            (8.4, 8.6, 8.5, 0.5),
        ]);

        let fast = compute_4d_pareto_flags(&pts);
        let naive = naive_4d_pareto_flags(&pts);
        assert_eq!(fast, naive);

        // 2. All-identical tuples must all be non-dominated
        let all_tied = vec![(7.5, 7.4, 7.3, 1.2); 12];
        assert_eq!(compute_4d_pareto_flags(&all_tied), vec![true; 12]);
        assert_eq!(compute_4d_pareto_flags(&[]), Vec::<bool>::new());
    }
}
