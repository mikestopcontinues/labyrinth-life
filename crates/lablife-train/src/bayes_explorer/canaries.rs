use crate::bayes_worker::CellOutput;
use crate::eval::ArenaMatchAccumulator;
use crate::rules_lab::RulesLabAxes;
use lablife_rules::types::Power;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Cumulative activation counters per active `v13` mechanic across measured cells.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MechanicActivationTotals {
    pub card_sanctuary_games: usize,
    pub card_sanctuary_uses: u64,
    pub perim_self_sanctuary_games: usize,
    pub perim_self_sanctuary_uses: u64,
    pub charm_peek_swap_games: usize,
    pub charm_swaps: u64,
    pub charm_flip_peek_games: usize,
    pub charm_peeks: u64,
    pub philosophy_active_games: usize,
    pub philosophy_uses: u64,
    pub local_teleport_games: usize,
    pub local_teleport_stealth_uses: u64,
    pub void_swap_games: usize,
    pub void_swaps: u64,
    pub void_pick_hand_games: usize,
    pub pick_goal_from_hand_actions: u64,
    pub chapters_active_games: usize,
    pub chapter_pivots: u64,
    pub side_hustle_active_games: usize,
    pub side_hustle_triggers: u64,
    pub greed_reinv_active_games: usize,
    pub greed_reinventions: u64,
}

/// Accumulates `v13` mechanic activation counters for one measured symmetric cell.
pub fn accumulate_mechanic_totals(
    t: &mut MechanicActivationTotals,
    ax: &RulesLabAxes,
    sym: &ArenaMatchAccumulator,
) {
    let g = sym.games;
    if g == 0 {
        return;
    }
    if ax.sanctuary_slot != "none" {
        if matches!(
            ax.sanctuary_mode.as_str(),
            "card-only" | "self-or-card" | "self-and-card"
        ) {
            t.card_sanctuary_games += g;
            t.card_sanctuary_uses += sym.sanc_card_sum.round() as u64;
        }
        if matches!(
            ax.sanctuary_mode.as_str(),
            "self-or-perim" | "self-and-perim" | "self-or-card" | "self-and-card"
        ) {
            t.perim_self_sanctuary_games += g;
            t.perim_self_sanctuary_uses += (sym.sanc_self_sum + sym.sanc_perim_sum).round() as u64;
        }
    }
    if ax.charm_mode == "peek-and-swap" {
        t.charm_peek_swap_games += g;
        t.charm_swaps += sym.charm_swaps_sum.round() as u64;
    }
    if matches!(ax.charm_mode.as_str(), "flip-and-peek" | "peek-and-swap") {
        t.charm_flip_peek_games += g;
        t.charm_peeks += sym.charm_peeks_sum.round() as u64;
    }
    if ax.sanctuary_slot != "philosophy" {
        t.philosophy_active_games += g;
        t.philosophy_uses += sym.pwr_totals[Power::Philosophy.index()];
    }
    if ax.stealth_mode == "local-teleport" {
        t.local_teleport_games += g;
        t.local_teleport_stealth_uses += sym.pwr_totals[Power::Stealth.index()];
    }
    if matches!(
        ax.goal_swap.as_str(),
        "draw2-pick1" | "draw1-pick-hand" | "keep-goal-hand"
    ) {
        t.void_swap_games += g;
        t.void_swaps += sym.void_swap_sum.round() as u64;
    }
    if matches!(ax.goal_swap.as_str(), "draw1-pick-hand" | "keep-goal-hand") {
        t.void_pick_hand_games += g;
        t.pick_goal_from_hand_actions += sym.pick_goal_from_hand_sum.round() as u64;
    }
    if ax.chapters_mode != "off" && !ax.chapters_mode.is_empty() {
        t.chapters_active_games += g;
        t.chapter_pivots += sym.chapter_pivots_sum.round() as u64;
    }
    if ax.side_hustle_mode != "off" && !ax.side_hustle_mode.is_empty() {
        t.side_hustle_active_games += g;
        t.side_hustle_triggers += sym.side_hustle_triggers_sum.round() as u64;
    }
    if ax.greed_reinvention == "on" {
        t.greed_reinv_active_games += g;
        t.greed_reinventions += sym.greed_reinventions_sum.round() as u64;
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanaryAlert {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CanaryReport {
    pub healthy: bool,
    pub non_finite_count: usize,
    pub high_fizzle_count: usize,
    pub dead_mechanic_count: usize,
    pub high_seat_skew_count: usize,
    pub high_stall_count: usize,
    pub alerts: Vec<CanaryAlert>,
}

const MAX_ALERTS_STORED: usize = 24;
const DEAD_MECHANIC_MIN_GAMES: usize = 20;

fn push_alert(alerts: &mut Vec<CanaryAlert>, alert: CanaryAlert) {
    if alerts.len() < MAX_ALERTS_STORED {
        alerts.push(alert);
    }
}

fn check_row_finite(row: &lablife_lab::LabRow) -> Option<&'static str> {
    let vals: [(&'static str, f32); 24] = [
        ("expert_rank_score", row.expert_rank_score),
        ("club_rank_score", row.club_rank_score),
        ("policy_rank_score", row.policy_rank_score),
        ("exp_minus_clb_rank", row.exp_minus_clb_rank),
        ("clb_minus_pol_rank", row.clb_minus_pol_rank),
        ("avg_kl_policy_prior", row.avg_kl_policy_prior),
        ("avg_q_spread", row.avg_q_spread),
        ("avg_turns", row.avg_turns),
        ("p95_turns", row.p95_turns),
        ("turns_cv", row.turns_cv),
        ("sd_rate", row.sd_rate),
        ("draw_rate", row.draw_rate),
        ("avg_late_lead_changes", row.avg_late_lead_changes),
        ("second_half_close_tension", row.second_half_close_tension),
        (
            "midpoint_leader_conversion_lift",
            row.midpoint_leader_conversion_lift,
        ),
        ("avg_runner_up_margin", row.avg_runner_up_margin),
        (
            "unclamped_punished_turn_rate",
            row.unclamped_punished_turn_rate,
        ),
        ("void_rate_when_goal_live", row.void_rate_when_goal_live),
        ("dead_end_dodge_rate", row.dead_end_dodge_rate),
        ("scoring_turn_rate", row.scoring_turn_rate),
        ("max_seat_skew", row.max_seat_skew),
        ("max_power_fizzle_rate", row.max_power_fizzle_rate),
        ("power_bt_spread", row.power_bt_spread),
        ("pareto_mean", row.pareto_mean),
    ];
    vals.into_iter()
        .find_map(|(name, v)| (!v.is_finite()).then_some(name))
}

fn check_cell_canaries(r: &mut CanaryReport, key: &str, cell: &CellOutput) {
    let row = &cell.row;
    let u = &cell.uncertainty;
    if let Some(field) = check_row_finite(row) {
        r.non_finite_count += 1;
        push_alert(
            &mut r.alerts,
            CanaryAlert {
                code: "non_finite",
                message: format!("non-finite metric `{field}` in {key}"),
                cell_key: Some(key.to_owned()),
                value: None,
            },
        );
    }
    if u.max_fizzle_den >= 20 && row.max_power_fizzle_rate > 0.10 {
        r.high_fizzle_count += 1;
        push_alert(
            &mut r.alerts,
            CanaryAlert {
                code: "high_fizzle",
                message: format!(
                    "max_power_fizzle_rate={:.1}% > 10% (den={})",
                    row.max_power_fizzle_rate * 100.0,
                    u.max_fizzle_den
                ),
                cell_key: Some(key.to_owned()),
                value: Some(f64::from(row.max_power_fizzle_rate)),
            },
        );
    }
    if u.sym_games >= 20 && row.max_seat_skew > 0.15 {
        r.high_seat_skew_count += 1;
        push_alert(
            &mut r.alerts,
            CanaryAlert {
                code: "high_seat_skew",
                message: format!(
                    "max_seat_skew={:.3} > 0.15 (n={})",
                    row.max_seat_skew, u.sym_games
                ),
                cell_key: Some(key.to_owned()),
                value: Some(f64::from(row.max_seat_skew)),
            },
        );
    }
    let sd_draw = row.effective_sd_or_draw_rate();
    if u.sym_games >= 12 && sd_draw > 0.20 {
        r.high_stall_count += 1;
        push_alert(
            &mut r.alerts,
            CanaryAlert {
                code: "high_stall_or_draw",
                message: format!(
                    "sd_or_draw_rate={:.1}% > 20% (n={})",
                    sd_draw * 100.0,
                    u.sym_games
                ),
                cell_key: Some(key.to_owned()),
                value: Some(f64::from(sd_draw)),
            },
        );
    }
}

/// Evaluates constant-time `O(batch_cells)` per-batch anomaly canaries (non-finite, fizzle,
/// seat skew, stall/draw) on the GPU pump thread; full dead-mechanic scans run on `prep_pool`.
#[must_use]
pub fn evaluate_batch_canaries(cells: &[CellOutput]) -> CanaryReport {
    let mut r = CanaryReport::default();
    for cell in cells {
        check_cell_canaries(&mut r, &cell.cell_key, cell);
    }
    r.healthy = r.non_finite_count == 0
        && r.high_fizzle_count == 0
        && r.dead_mechanic_count == 0
        && r.high_seat_skew_count == 0
        && r.high_stall_count == 0;
    r
}

/// Evaluates Stage-2 automatic anomaly canaries over measured cells and optional mechanic totals:
/// (a) non-finite/NaN metrics, (b) fizzle > 10%, (c) zero-activation dead mechanics on active
/// grid options (`>= 20` games), (d) severe seat skew > 0.15 (`n >= 20`), and (e) stall/draw > 20%
/// (`n >= 12`).
#[must_use]
pub fn evaluate_canaries(
    measured: &BTreeMap<String, CellOutput>,
    totals: Option<&MechanicActivationTotals>,
) -> CanaryReport {
    let mut r = CanaryReport::default();
    for (key, cell) in measured {
        check_cell_canaries(&mut r, key, cell);
    }

    if let Some(t) = totals {
        let checks: [(&'static str, usize, u64); 11] = [
            (
                "card_sanctuary",
                t.card_sanctuary_games,
                t.card_sanctuary_uses,
            ),
            (
                "perim_self_sanctuary",
                t.perim_self_sanctuary_games,
                t.perim_self_sanctuary_uses,
            ),
            (
                "charm_peek_and_swap",
                t.charm_peek_swap_games,
                t.charm_swaps,
            ),
            ("charm_peeks", t.charm_flip_peek_games, t.charm_peeks),
            (
                "philosophy_power",
                t.philosophy_active_games,
                t.philosophy_uses,
            ),
            (
                "stealth_local_teleport",
                t.local_teleport_games,
                t.local_teleport_stealth_uses,
            ),
            ("void_goal_swap", t.void_swap_games, t.void_swaps),
            (
                "pick_goal_from_hand",
                t.void_pick_hand_games,
                t.pick_goal_from_hand_actions,
            ),
            ("chapter_pivots", t.chapters_active_games, t.chapter_pivots),
            (
                "side_hustle_triggers",
                t.side_hustle_active_games,
                t.side_hustle_triggers,
            ),
            (
                "greed_reinventions",
                t.greed_reinv_active_games,
                t.greed_reinventions,
            ),
        ];
        for (name, games, uses) in checks {
            if games >= DEAD_MECHANIC_MIN_GAMES && uses == 0 {
                r.dead_mechanic_count += 1;
                push_alert(
                    &mut r.alerts,
                    CanaryAlert {
                        code: "dead_mechanic",
                        message: format!(
                            "zero activations for `{name}` across {games} measured games"
                        ),
                        cell_key: None,
                        value: Some(0.0),
                    },
                );
            }
        }
    }

    r.healthy = r.non_finite_count == 0
        && r.high_fizzle_count == 0
        && r.dead_mechanic_count == 0
        && r.high_seat_skew_count == 0
        && r.high_stall_count == 0;
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bayes_worker::CellUncertaintySummary;
    use crate::rules_lab::{RawCellAccumulator, RulesLabAxes, build_rules_lab_row};

    fn mk_cell(key: &str) -> CellOutput {
        let ax = RulesLabAxes::canonical_baseline();
        let acc = RawCellAccumulator::new(key.to_owned(), 4, 18);
        let mut row = build_rules_lab_row(
            13,
            key,
            key,
            &ax,
            4,
            18,
            24,
            acc.sym.finalize(),
            None,
            None,
            None,
        );
        row.sd_rate = 0.0;
        row.draw_rate = 0.0;
        row.sd_or_draw_rate = Some(0.0);
        row.max_power_fizzle_rate = 0.0;
        row.max_seat_skew = 0.0;
        let uncertainty = CellUncertaintySummary {
            key: key.to_owned(),
            players: 4,
            target: 18,
            games_per_match: 24,
            sym_games: 24,
            ec_games: 24,
            cp_games: 0,
            pol0_games: 0,
            ec_block_count: 0,
            ec_gap_se: None,
            cp_block_count: 0,
            cp_gap_se: None,
            ec_margin_mean: None,
            ec_margin_se: None,
            ec_gap_margin_corr: None,
            cp_margin_mean: None,
            cp_margin_se: None,
            cp_gap_margin_corr: None,
            pol0_means: None,
            sym_by_deal: Vec::new(),
            pol0_by_deal: Vec::new(),
            turns_se: None,
            late_lc_se: None,
            close_2nd_se: None,
            ru_margin_se: None,
            kl_se: None,
            q_spread_se: None,
            dead_ends_se: None,
            voids_se: None,
            sd_count: 0,
            draw_count: 0,
            sd_or_draw_count: Some(0),
            vvl_tot: 0,
            ded_tot: 0,
            mv_tot: 100,
            unclamp_tot: 5,
            scoring_turn_tot: 50,
            pturn_tot: 100,
            max_fizzle_num: 0,
            max_fizzle_den: 24,
        };
        CellOutput {
            cell_key: key.to_owned(),
            row,
            uncertainty,
        }
    }

    #[test]
    fn evaluate_canaries_catches_all_five_alert_classes_and_passes_clean_report() {
        let clean_map = BTreeMap::from([("clean".to_owned(), mk_cell("clean"))]);
        let clean_totals = MechanicActivationTotals {
            card_sanctuary_games: 24,
            card_sanctuary_uses: 5,
            ..MechanicActivationTotals::default()
        };
        let ok = evaluate_canaries(&clean_map, Some(&clean_totals));
        assert!(
            ok.healthy,
            "clean report should be healthy: {:?}",
            ok.alerts
        );

        let mut c_nan = mk_cell("nan");
        c_nan.row.avg_turns = f32::NAN;
        let mut c_fizzle = mk_cell("fizzle");
        c_fizzle.row.max_power_fizzle_rate = 0.15;
        let mut c_skew = mk_cell("skew");
        c_skew.row.max_seat_skew = 0.22;
        let mut c_stall = mk_cell("stall");
        c_stall.row.sd_or_draw_rate = Some(0.25);

        let bad_map = BTreeMap::from([
            ("nan".to_owned(), c_nan),
            ("fizzle".to_owned(), c_fizzle),
            ("skew".to_owned(), c_skew),
            ("stall".to_owned(), c_stall),
        ]);
        let dead_totals = MechanicActivationTotals {
            card_sanctuary_games: 24,
            card_sanctuary_uses: 0,
            void_pick_hand_games: 24,
            pick_goal_from_hand_actions: 0,
            chapters_active_games: 24,
            chapter_pivots: 0,
            ..MechanicActivationTotals::default()
        };
        let bad = evaluate_canaries(&bad_map, Some(&dead_totals));
        assert!(!bad.healthy);
        assert_eq!(bad.non_finite_count, 1);
        assert_eq!(bad.high_fizzle_count, 1);
        assert_eq!(bad.dead_mechanic_count, 3);
        assert_eq!(bad.high_seat_skew_count, 1);
        assert_eq!(bad.high_stall_count, 1);

        let batch_cells: Vec<CellOutput> = bad_map.into_values().collect();
        let batch_rep = evaluate_batch_canaries(&batch_cells);
        assert!(!batch_rep.healthy);
        assert_eq!(batch_rep.non_finite_count, 1);
        assert_eq!(batch_rep.high_fizzle_count, 1);
        assert_eq!(batch_rep.dead_mechanic_count, 0);
        assert_eq!(batch_rep.high_seat_skew_count, 1);
        assert_eq!(batch_rep.high_stall_count, 1);
    }

    #[test]
    fn accumulate_mechanic_totals_tracks_granular_v13_sub_modes() {
        let mut t = MechanicActivationTotals::default();
        let ax = RulesLabAxes {
            goal_swap: "draw1-pick-hand".into(),
            charm_mode: "peek-and-swap".into(),
            chapters_mode: "midlife-50".into(),
            side_hustle_mode: "luck-only".into(),
            greed_reinvention: "on".into(),
            ..RulesLabAxes::canonical_baseline()
        };
        let mut acc = ArenaMatchAccumulator::new(4);
        acc.games = 20;
        acc.charm_peeks_sum = 7.0;
        acc.charm_swaps_sum = 3.0;
        acc.pick_goal_from_hand_sum = 5.0;
        acc.chapter_pivots_sum = 11.0;
        acc.side_hustle_triggers_sum = 4.0;
        acc.greed_reinventions_sum = 9.0;
        accumulate_mechanic_totals(&mut t, &ax, &acc);
        assert_eq!(t.charm_flip_peek_games, 20);
        assert_eq!(t.charm_peeks, 7);
        assert_eq!(t.charm_peek_swap_games, 20);
        assert_eq!(t.charm_swaps, 3);
        assert_eq!(t.void_pick_hand_games, 20);
        assert_eq!(t.pick_goal_from_hand_actions, 5);
        assert_eq!(t.chapters_active_games, 20);
        assert_eq!(t.chapter_pivots, 11);
        assert_eq!(t.side_hustle_active_games, 20);
        assert_eq!(t.side_hustle_triggers, 4);
        assert_eq!(t.greed_reinv_active_games, 20);
        assert_eq!(t.greed_reinventions, 9);
    }
}
