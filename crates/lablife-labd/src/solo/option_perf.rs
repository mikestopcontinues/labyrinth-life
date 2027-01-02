//! Unconfounded Solo (1P) option-family performance & confidence summaries per mode and axis,
//! computed directly from [`MultiModeSurrogate::predict_marginal_axes_for_mode`] and measured
//! `(screen, high)` cell observations inside [`super::tuner_fit::SoloSurrogateSession`].

use super::tuner_fit::MeasuredSoloCell;
use crate::option_perf::{
    OptionFamilyPerfWire, OptionLevelEvidence, build_family_perf_from_posterior,
};
use lablife_lab::surrogate::{
    MultiModeActiveMask, MultiModeCellId, MultiModeFactorSpace, MultiModeSurrogate,
};
use std::collections::{BTreeMap, HashMap};

const SOLO_METRIC_LABEL: &str = "Solo Score";

#[derive(Default)]
struct LevelTallies {
    measured: usize,
    high: usize,
    best_high_observed: Option<f64>,
    best_screen_observed: Option<f64>,
}

/// Computes per-`(mode_id, axis_name)` option performance summaries from a fitted
/// [`MultiModeSurrogate`] and the measured cell lookup table (unscoped across all tested levels).
#[must_use]
pub fn compute_solo_option_performance<S: std::hash::BuildHasher>(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    measured_by_cell: &HashMap<MultiModeCellId, MeasuredSoloCell, S>,
) -> BTreeMap<String, BTreeMap<String, OptionFamilyPerfWire>> {
    compute_solo_option_performance_scoped(space, surrogate, measured_by_cell, None)
}

/// Computes per-`(mode_id, axis_name)` option performance summaries using
/// [`MultiModeSurrogate::predict_marginal_axes_for_mode_scoped`] so toggling disabled companion
/// options never inflates marginal SEs or shifts the active slice's counterfactual baseline,
/// while preserving historical `measured_count` tallies across all observed cells.
#[must_use]
pub fn compute_solo_option_performance_scoped<S: std::hash::BuildHasher>(
    space: &MultiModeFactorSpace,
    surrogate: &MultiModeSurrogate,
    measured_by_cell: &HashMap<MultiModeCellId, MeasuredSoloCell, S>,
    active_mask: Option<&MultiModeActiveMask>,
) -> BTreeMap<String, BTreeMap<String, OptionFamilyPerfWire>> {
    // Tally measured/high counts and peak observed score (separated by fidelity so screen
    // placeholder scores never outrank real high-fidelity peaks) per `(mode, axis, level)`.
    let mut tallies: Vec<Vec<Vec<LevelTallies>>> = (0..space.mode_count())
        .map(|mode_idx| {
            space.mode_adapter(mode_idx).map_or_else(Vec::new, |ad| {
                let sp = ad.space();
                (0..sp.axis_count())
                    .map(|ax_i| {
                        let n_lvls = sp.axis(ax_i).map_or(0, |a| a.levels.len());
                        (0..n_lvls).map(|_| LevelTallies::default()).collect()
                    })
                    .collect()
            })
        })
        .collect();

    for (&cell, m) in measured_by_cell {
        let Some(ad) = space.mode_adapter(cell.mode_idx) else {
            continue;
        };
        let Some(coords) = ad.space().decode_index(cell.local_cell_idx) else {
            continue;
        };
        let is_high = m.fidelity == "high";
        let score = m.solo_score;
        for (ax_i, &lvl_i) in coords.iter().enumerate() {
            if let Some(slot) = tallies
                .get_mut(cell.mode_idx)
                .and_then(|m_vec| m_vec.get_mut(ax_i))
                .and_then(|a_vec| a_vec.get_mut(lvl_i))
            {
                slot.measured += 1;
                if is_high {
                    slot.high += 1;
                    if score.is_finite() && slot.best_high_observed.is_none_or(|prev| score > prev)
                    {
                        slot.best_high_observed = Some(score);
                    }
                } else if score.is_finite()
                    && slot.best_screen_observed.is_none_or(|prev| score > prev)
                {
                    slot.best_screen_observed = Some(score);
                }
            }
        }
    }

    let mut out = BTreeMap::new();
    for mode_idx in 0..space.mode_count() {
        let Some(mode_id) = space.mode_id(mode_idx) else {
            continue;
        };
        let Ok(axis_posts) =
            surrogate.predict_marginal_axes_for_mode_scoped(space, mode_idx, active_mask)
        else {
            continue;
        };
        let mode_delta = surrogate.mode_score_delta(mode_idx).0;
        let mut mode_map = BTreeMap::new();
        for (ax_i, post) in axis_posts.into_iter().enumerate() {
            let levels: Vec<OptionLevelEvidence> = post
                .level_values
                .iter()
                .enumerate()
                .map(|(lvl_i, val)| {
                    let t = tallies
                        .get(mode_idx)
                        .and_then(|mv| mv.get(ax_i))
                        .and_then(|av| av.get(lvl_i));
                    let best_observed = t.and_then(|x| {
                        x.best_high_observed
                            .or_else(|| x.best_screen_observed.map(|s| s + mode_delta))
                    });
                    OptionLevelEvidence {
                        value: val.clone(),
                        mean_score: post.level_means.get(lvl_i).copied().unwrap_or(f64::NAN),
                        measured_count: t.map_or(0, |x| x.measured),
                        high_fidelity_count: t.map_or(0, |x| x.high),
                        best_observed,
                    }
                })
                .collect();
            let seed_key = format!("solo-opt-perf:{mode_id}:{}", post.axis_name);
            let fam = build_family_perf_from_posterior(
                &post.axis_name,
                SOLO_METRIC_LABEL,
                &levels,
                &post.cov_matrix,
                &seed_key,
            );
            mode_map.insert(post.axis_name, fam);
        }
        out.insert(mode_id.to_owned(), mode_map);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::option_perf::OptionConfidence;
    use crate::solo::tuner_fit::MeasuredSoloPillars;
    use lablife_lab::surrogate::{
        EvalFidelity, FactorAxisSpec, ModeSliceSpec, MultiModeObservation, MultiModeSpaceSpec,
        MultiModeSurrogateConfig, SoloFactorSpaceSpec, fit_multi_mode_surrogate,
    };

    #[test]
    fn computes_solo_mode_option_perf_and_masks_untested_level() {
        let spec = MultiModeSpaceSpec {
            modes: vec![ModeSliceSpec {
                mode_id: "shadow-hunt".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec {
                            name: "torches".to_owned(),
                            levels: vec!["2".to_owned(), "3".to_owned(), "4".to_owned()],
                        },
                        FactorAxisSpec {
                            name: "deck_size".to_owned(),
                            levels: vec!["24".to_owned(), "28".to_owned(), "30".to_owned()],
                        },
                        FactorAxisSpec {
                            name: "target_points".to_owned(),
                            levels: vec!["6".to_owned(), "8".to_owned(), "10".to_owned()],
                        },
                    ],
                    forbidden_pairs: Vec::new(),
                    interactions: Vec::new(),
                },
            }],
            shared_axes: vec!["deck_size".to_owned()],
        };
        let space = MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("{e}"));
        let mut obs = Vec::new();
        let mut measured = HashMap::new();
        for cell in space.enumerate_mode_cells(0) {
            let lvls = space
                .cell_axis_levels(cell)
                .unwrap_or_else(|e| unreachable!("{e}"));
            let t = lvls.get("torches").map_or("", String::as_str);
            if t == "4" {
                continue; // leave torches=4 untested!
            }
            let score = if t == "3" { 84.0 } else { 77.0 };
            obs.push(MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score,
                score_se: 0.5,
                appeal: 7.4,
                appeal_se: 0.05,
            });
            measured.insert(
                cell,
                MeasuredSoloCell {
                    config_id: format!("c-{}", cell.local_cell_idx),
                    label: "lbl".to_owned(),
                    fidelity: "high",
                    solo_score: score,
                    score_se: 0.5,
                    solo_bgg: 7.4,
                    bgg_se: 0.05,
                    combined_box_bgg: 7.4,
                    shared_box_uplift: 0.0,
                    win_rate: Some(0.48),
                    avg_turns: Some(18.0),
                    games_tested: 96,
                    pass_phase0: true,
                    pillars: MeasuredSoloPillars {
                        sk: 80.0,
                        dr: 80.0,
                        tn: 80.0,
                        ae: 80.0,
                        sf: 80.0,
                        mn: 80.0,
                    },
                },
            );
        }
        let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
            .unwrap_or_else(|e| unreachable!("{e}"));
        let perf = compute_solo_option_performance(&space, &surr, &measured);
        let sh = perf.get("shadow-hunt");
        assert!(sh.is_some());
        if let Some(m) = sh
            && let Some(tf) = m.get("torches")
        {
            assert_eq!(tf.leader_value.as_deref(), Some("3"));
            assert!(
                tf.spread > 4.0,
                "expected clear spread > 4.0, got {}",
                tf.spread
            );
            assert_eq!(
                tf.options.get("4").map(|o| o.confidence),
                Some(OptionConfidence::Untested)
            );
            assert_eq!(
                tf.options.get("3").and_then(|o| o.delta_vs_leader),
                Some(0.0)
            );
            assert!(
                tf.options
                    .get("2")
                    .and_then(|o| o.delta_vs_leader)
                    .unwrap_or(0.0)
                    < -4.0
            );
        }
    }

    #[test]
    fn scoped_solo_option_perf_excludes_disabled_companion_cells_from_se() {
        let spec = MultiModeSpaceSpec {
            modes: vec![ModeSliceSpec {
                mode_id: "shadow-hunt".to_owned(),
                space: SoloFactorSpaceSpec {
                    axes: vec![
                        FactorAxisSpec {
                            name: "torches".to_owned(),
                            levels: vec!["2".to_owned(), "3".to_owned()],
                        },
                        FactorAxisSpec {
                            name: "deck_size".to_owned(),
                            levels: vec!["24".to_owned(), "26".to_owned()],
                        },
                        FactorAxisSpec {
                            name: "target_points".to_owned(),
                            levels: vec!["6".to_owned(), "10".to_owned()],
                        },
                    ],
                    forbidden_pairs: Vec::new(),
                    interactions: Vec::new(),
                },
            }],
            shared_axes: vec!["deck_size".to_owned()],
        };
        let space = MultiModeFactorSpace::try_new(&spec).unwrap_or_else(|e| unreachable!("{e}"));
        let mut obs = Vec::new();
        let mut measured = HashMap::new();
        for cell in space.enumerate_mode_cells(0) {
            let lvls = space
                .cell_axis_levels(cell)
                .unwrap_or_else(|e| unreachable!("{e}"));
            let t = lvls.get("torches").map_or("", String::as_str);
            let tp = lvls.get("target_points").map_or("", String::as_str);
            let score = if t == "3" { 82.0 } else { 78.0 } + if tp == "10" { -10.0 } else { 0.0 };
            let se = if tp == "10" { 6.0 } else { 0.4 };
            obs.push(MultiModeObservation {
                cell,
                fidelity: EvalFidelity::High,
                score,
                score_se: se,
                appeal: 7.4,
                appeal_se: 0.05,
            });
            measured.insert(
                cell,
                MeasuredSoloCell {
                    config_id: format!("c-{}", cell.local_cell_idx),
                    label: "lbl".to_owned(),
                    fidelity: "high",
                    solo_score: score,
                    score_se: se,
                    solo_bgg: 7.4,
                    bgg_se: 0.05,
                    combined_box_bgg: 7.4,
                    shared_box_uplift: 0.0,
                    win_rate: Some(0.48),
                    avg_turns: Some(18.0),
                    games_tested: 96,
                    pass_phase0: true,
                    pillars: MeasuredSoloPillars {
                        sk: 80.0,
                        dr: 80.0,
                        tn: 80.0,
                        ae: 80.0,
                        sf: 80.0,
                        mn: 80.0,
                    },
                },
            );
        }
        let surr = fit_multi_mode_surrogate(&space, &obs, &MultiModeSurrogateConfig::default())
            .unwrap_or_else(|e| unreachable!("{e}"));
        let mut sweep_cfg =
            space.default_sweep_config(lablife_lab::surrogate::MultiModeSamplerConfig {
                screen_budget: 12,
                promote_budget: 4,
                min_per_mode_screen: 1,
                frontier_alpha: 0.65,
            });
        sweep_cfg
            .modes
            .entry("shadow-hunt".to_owned())
            .or_default()
            .insert("target_points".to_owned(), vec!["6".to_owned()]);
        let mask = space
            .compile_active_mask(&sweep_cfg)
            .unwrap_or_else(|e| unreachable!("{e}"));
        let unscoped = compute_solo_option_performance(&space, &surr, &measured);
        let scoped = compute_solo_option_performance_scoped(&space, &surr, &measured, Some(&mask));
        let fam = scoped
            .get("shadow-hunt")
            .and_then(|m| m.get("target_points"));
        assert!(fam.is_some());
        if let Some(f) = fam {
            // Disabled target_points=10 retains its real historical measured count (4 cells).
            assert_eq!(f.options.get("10").map(|o| o.measured_count), Some(4));
            assert_eq!(f.options.get("6").map(|o| o.measured_count), Some(4));
        }
        let torches_unscoped = unscoped
            .get("shadow-hunt")
            .and_then(|m| m.get("torches"))
            .and_then(|f| f.options.get("2"))
            .and_then(|o| o.delta_se);
        let torches_scoped = scoped
            .get("shadow-hunt")
            .and_then(|m| m.get("torches"))
            .and_then(|f| f.options.get("2"))
            .and_then(|o| o.delta_se);
        assert!(torches_scoped.is_some_and(f64::is_finite));
        assert!(torches_unscoped.is_some_and(f64::is_finite));
    }
}
