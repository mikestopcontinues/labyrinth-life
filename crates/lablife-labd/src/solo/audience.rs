//! Live Solo (1P) BGG audience scoring & shared-box portfolio evaluation backed directly by
//! `lablife_audience::solo` (`try_evaluate_solo_eval_profile`, `try_evaluate_shared_box_portfolio`).

use lablife_audience::solo::{
    DEFAULT_PAIR_RULES_OVERHEAD_BGG, SharedBoxPortfolioSummary, SoloAudienceResult,
    SoloEvalProfileInput, SoloPortfolioEntry, try_evaluate_shared_box_portfolio,
    try_evaluate_solo_eval_profile,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

/// Calibrated fallback MP box baseline BGG used when no cached MP snapshot is loaded yet.
pub const DEFAULT_BASE_MP_BGG: f64 = 7.40;
/// Share of box voters weighing the 1P mode when computing shared-box 1–6P uplift.
pub const DEFAULT_SOLO_VOTER_SHARE: f64 = 0.22;

const TIER_PREFERENCE: &[&str] = &["az", "pol", "exp128", "clb32", "grd", "rnd"];

/// Combined live `lablife_audience::solo` rating and shared-box uplift for one solo config.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSoloAudienceEval {
    pub profile_tier: Option<String>,
    pub solo_bgg: f64,
    pub solo_best_pct: f64,
    pub solo_rec_pct: f64,
    pub solo_not_rec_pct: f64,
    pub puzzle_tactician_bgg: f64,
    pub brisk_lunchbreak_bgg: f64,
    pub automa_skeptic_bgg: f64,
    pub bounce_flags: Vec<String>,
    pub base_mp_bgg: f64,
    pub combined_box_bgg: f64,
    pub solo_uplift_delta: f64,
    #[serde(rename = "recommended1POnBox")]
    pub recommended_1p_on_box: bool,
}

/// Top-level shared-box summary returned on `GET /api/solo`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSharedBoxSummary {
    pub base_mp_bgg: f64,
    pub base_mp_bgg_source: &'static str,
    pub solo_voter_share: f64,
    pub best_config_id: String,
    pub best_archetype: String,
    pub best_label: String,
    pub best_solo_bgg: f64,
    pub combined_box_bgg: f64,
    pub solo_uplift_delta: f64,
    #[serde(rename = "recommended1POnBox")]
    pub recommended_1p_on_box: bool,
    pub mode_count_scored: usize,
}

/// Single-mode entry inside [`LiveSharedBoxPortfolio`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePortfolioSingle {
    pub config_id: String,
    pub archetype: String,
    pub label: String,
    pub solo_bgg: f64,
    pub combined_box_bgg: f64,
    pub solo_uplift_delta: f64,
}

/// Distinct-archetype 2-mode pair comparison inside [`LiveSharedBoxPortfolio`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePortfolioPair {
    pub first_config_id: String,
    pub second_config_id: String,
    pub first_archetype: String,
    pub second_archetype: String,
    pub first_label: String,
    pub second_label: String,
    pub envelope_solo_bgg: f64,
    pub pair_solo_bgg: f64,
    pub pair_combined_box_bgg: f64,
    pub pair_solo_uplift_delta: f64,
    pub pair_incremental_uplift: f64,
    pub pair_rules_overhead_bgg: f64,
    pub recommended_two_modes: bool,
}

/// Wire DTO wrapping [`SharedBoxPortfolioSummary`] for `GET /api/solo`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSharedBoxPortfolio {
    pub base_mp_bgg: f64,
    pub solo_voter_share: f64,
    pub pair_rules_overhead_bgg: f64,
    pub candidates_evaluated: usize,
    pub best_single: LivePortfolioSingle,
    pub best_pair: Option<LivePortfolioPair>,
}

/// Picks the highest-strength imperfect-info evaluation tier JSON object for a config.
pub(crate) fn pick_primary_tier_json(tiers: &[Value]) -> Option<&Value> {
    for preferred in TIER_PREFERENCE {
        if let Some(hit) = tiers
            .iter()
            .find(|t| t.get("agentTier").and_then(Value::as_str) == Some(*preferred))
        {
            return Some(hit);
        }
    }
    tiers.last()
}

fn get_f64(obj: &Value, key: &str, fallback: f64) -> f64 {
    obj.get(key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(fallback)
}

fn evaluate_config_live_audience_with_result(
    config: &Value,
    base_mp_bgg: f64,
    solo_voter_share: f64,
) -> Option<(LiveSoloAudienceEval, SoloAudienceResult)> {
    let archetype = config.get("archetype").and_then(Value::as_str)?;
    let label = config.get("label").and_then(Value::as_str)?;
    let score = config.get("score")?;
    let tiers = config
        .get("tiers")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let primary = pick_primary_tier_json(tiers);
    let profile_tier = primary
        .and_then(|t| t.get("agentTier").and_then(Value::as_str))
        .map(ToOwned::to_owned);

    let extra_rules_count = config
        .get("commonAxes")
        .and_then(Value::as_array)
        .map_or(0, |arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter(|c| {
                    c.contains("Wake collapse")
                        || c.contains("Erode")
                        || c.contains("Restless Labyrinth")
                        || c.contains("Sanctuary")
                })
                .count()
        });

    let input = SoloEvalProfileInput {
        archetype: archetype.to_owned(),
        label: label.to_owned(),
        sk: get_f64(score, "sk", 50.0),
        dr: get_f64(score, "dr", 50.0),
        tn: get_f64(score, "tn", 50.0),
        ae: get_f64(score, "ae", 50.0),
        sf: get_f64(score, "sf", 50.0),
        mn: get_f64(score, "mn", 50.0),
        win_rate: primary
            .map_or(0.42, |t| get_f64(t, "winRate", 0.42))
            .clamp(0.0, 1.0),
        avg_turns: primary
            .map_or(18.0, |t| get_f64(t, "avgTurns", 18.0))
            .clamp(6.0, 50.0),
        pure_rotary_rate: primary
            .map_or(0.0, |t| get_f64(t, "pureRotaryRate", 0.0))
            .clamp(0.0, 1.0),
        stall_rotary_rate: primary
            .map_or(0.0, |t| get_f64(t, "stallRotaryRate", 0.0))
            .clamp(0.0, 1.0),
        extra_rules_count,
    };

    let safe_base_mp = if base_mp_bgg.is_finite() {
        base_mp_bgg
    } else {
        DEFAULT_BASE_MP_BGG
    };
    let safe_voter_share = if solo_voter_share.is_finite() {
        solo_voter_share.clamp(0.0, 1.0)
    } else {
        DEFAULT_SOLO_VOTER_SHARE
    };
    let bundle = try_evaluate_solo_eval_profile(&input, safe_base_mp, safe_voter_share).ok()?;
    let eval = LiveSoloAudienceEval {
        profile_tier,
        solo_bgg: bundle.audience.solo_bgg,
        solo_best_pct: bundle.audience.solo_best_pct,
        solo_rec_pct: bundle.audience.solo_rec_pct,
        solo_not_rec_pct: bundle.audience.solo_not_rec_pct,
        puzzle_tactician_bgg: bundle.audience.puzzle_tactician_bgg,
        brisk_lunchbreak_bgg: bundle.audience.brisk_lunchbreak_bgg,
        automa_skeptic_bgg: bundle.audience.automa_skeptic_bgg,
        bounce_flags: bundle.audience.bounce_flags.clone(),
        base_mp_bgg: bundle.uplift.base_mp_bgg,
        combined_box_bgg: bundle.uplift.combined_box_bgg,
        solo_uplift_delta: bundle.uplift.solo_uplift_delta,
        recommended_1p_on_box: bundle.uplift.recommended_1p_on_box,
    };
    Some((eval, bundle.audience))
}

/// Evaluates one serialized solo config JSON object via `lablife_audience::solo`.
#[must_use]
pub fn evaluate_config_live_audience(
    config: &Value,
    base_mp_bgg: f64,
    solo_voter_share: f64,
) -> Option<LiveSoloAudienceEval> {
    evaluate_config_live_audience_with_result(config, base_mp_bgg, solo_voter_share)
        .map(|(eval, _)| eval)
}

fn map_portfolio_summary(
    summary: SharedBoxPortfolioSummary,
    labels_by_id: &HashMap<String, String>,
) -> LiveSharedBoxPortfolio {
    let best_single = LivePortfolioSingle {
        label: labels_by_id
            .get(&summary.best_single.config_id)
            .cloned()
            .unwrap_or_else(|| summary.best_single.audience.mode_id.clone()),
        config_id: summary.best_single.config_id,
        archetype: summary.best_single.archetype,
        solo_bgg: summary.best_single.audience.solo_bgg,
        combined_box_bgg: summary.best_single_combined_box_bgg,
        solo_uplift_delta: summary.best_single_uplift_delta,
    };
    let best_pair = summary.best_pair.map(|pair| LivePortfolioPair {
        first_label: labels_by_id
            .get(&pair.first_config_id)
            .cloned()
            .unwrap_or_else(|| pair.first_config_id.clone()),
        second_label: labels_by_id
            .get(&pair.second_config_id)
            .cloned()
            .unwrap_or_else(|| pair.second_config_id.clone()),
        first_config_id: pair.first_config_id,
        second_config_id: pair.second_config_id,
        first_archetype: pair.first_archetype,
        second_archetype: pair.second_archetype,
        envelope_solo_bgg: pair.envelope_solo_bgg,
        pair_solo_bgg: pair.effective_pair_solo_bgg,
        pair_combined_box_bgg: pair.combined_box_bgg,
        pair_solo_uplift_delta: pair.solo_uplift_delta,
        pair_incremental_uplift: pair.pair_incremental_uplift,
        pair_rules_overhead_bgg: pair.pair_rules_overhead_bgg,
        recommended_two_modes: pair.recommended_two_modes,
    });
    LiveSharedBoxPortfolio {
        base_mp_bgg: summary.base_mp_bgg,
        solo_voter_share: summary.solo_voter_share,
        pair_rules_overhead_bgg: summary.pair_rules_overhead_bgg,
        candidates_evaluated: summary.candidates_evaluated,
        best_single,
        best_pair,
    }
}

/// Attaches `liveAudience` to each config and returns both the dataset-level
/// [`LiveSharedBoxSummary`] and the 1-mode vs. 2-mode [`LiveSharedBoxPortfolio`]
/// evaluated across all scored non-control configs.
#[must_use]
pub fn attach_live_solo_audience(
    configs: &mut [Value],
    base_mp_bgg: f64,
    base_mp_bgg_source: &'static str,
    solo_voter_share: f64,
) -> (Option<LiveSharedBoxSummary>, Option<LiveSharedBoxPortfolio>) {
    let safe_base_mp = if base_mp_bgg.is_finite() {
        base_mp_bgg
    } else {
        DEFAULT_BASE_MP_BGG
    };
    let safe_voter_share = if solo_voter_share.is_finite() {
        solo_voter_share.clamp(0.0, 1.0)
    } else {
        DEFAULT_SOLO_VOTER_SHARE
    };
    let mut scored_count = 0usize;
    let mut best_non_ctrl: Option<(f64, String, String, String, LiveSoloAudienceEval)> = None;
    let mut best_any: Option<(f64, String, String, String, LiveSoloAudienceEval)> = None;
    let mut portfolio_entries: Vec<SoloPortfolioEntry> = Vec::new();
    let mut labels_by_id: HashMap<String, String> = HashMap::new();

    for cfg in configs.iter_mut() {
        let Some((eval, audience)) =
            evaluate_config_live_audience_with_result(cfg, safe_base_mp, safe_voter_share)
        else {
            continue;
        };
        scored_count += 1;
        let is_control = cfg
            .get("isControl")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cfg_id = cfg
            .get("configId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let arch = cfg
            .get("archetype")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let label = cfg
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        labels_by_id.insert(cfg_id.clone(), label.clone());

        if let Ok(live_val) = serde_json::to_value(&eval)
            && let Some(obj) = cfg.as_object_mut()
        {
            obj.insert("liveAudience".to_owned(), live_val);
        }

        if !is_control {
            portfolio_entries.push(SoloPortfolioEntry {
                config_id: cfg_id.clone(),
                archetype: arch.clone(),
                audience,
            });
        }

        let cand = (eval.solo_bgg, cfg_id, arch, label, eval);
        if !is_control && best_non_ctrl.as_ref().is_none_or(|b| cand.0 > b.0) {
            best_non_ctrl = Some(cand.clone());
        }
        if best_any.as_ref().is_none_or(|b| cand.0 > b.0) {
            best_any = Some(cand);
        }
    }

    let summary = best_non_ctrl.or(best_any).map(
        |(_, best_config_id, best_archetype, best_label, best_eval)| LiveSharedBoxSummary {
            base_mp_bgg: best_eval.base_mp_bgg,
            base_mp_bgg_source,
            solo_voter_share: safe_voter_share,
            best_config_id,
            best_archetype,
            best_label,
            best_solo_bgg: best_eval.solo_bgg,
            combined_box_bgg: best_eval.combined_box_bgg,
            solo_uplift_delta: best_eval.solo_uplift_delta,
            recommended_1p_on_box: best_eval.recommended_1p_on_box,
            mode_count_scored: scored_count,
        },
    );

    let portfolio = if portfolio_entries.is_empty() {
        None
    } else {
        try_evaluate_shared_box_portfolio(
            &portfolio_entries,
            safe_base_mp,
            safe_voter_share,
            DEFAULT_PAIR_RULES_OVERHEAD_BGG,
        )
        .ok()
        .map(|s| map_portfolio_summary(s, &labels_by_id))
    };

    (summary, portfolio)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn live_solo_audience_and_portfolio_score_canonical_profile_and_distinct_pair() {
        let mut configs = vec![
            json!({
                "configId": "cfg-shadow",
                "archetype": "shadow-hunt",
                "label": "shadow/strong",
                "isControl": false,
                "commonAxes": ["Open table", "Sanctuary"],
                "score": { "total": 88.6, "sk": 92.0, "dr": 88.0, "tn": 98.1, "ae": 89.1, "sf": 90.0, "mn": 94.8 },
                "tiers": [{
                    "agentTier": "az",
                    "winRate": 0.44,
                    "avgTurns": 30.0,
                    "pureRotaryRate": 0.05,
                    "stallRotaryRate": 0.01
                }]
            }),
            json!({
                "configId": "cfg-tour",
                "archetype": "patron-tour",
                "label": "tour/brisk",
                "isControl": false,
                "commonAxes": ["Open table"],
                "score": { "total": 85.4, "sk": 76.0, "dr": 82.0, "tn": 88.0, "ae": 94.0, "sf": 80.0, "mn": 86.0 },
                "tiers": [{
                    "agentTier": "az",
                    "winRate": 0.42,
                    "avgTurns": 12.0,
                    "pureRotaryRate": 0.02,
                    "stallRotaryRate": 0.00
                }]
            }),
            json!({
                "configId": "cfg-ctrl",
                "archetype": "shadow-hunt",
                "label": "shadow/control",
                "isControl": true,
                "commonAxes": ["Open table"],
                "score": { "total": 52.0, "sk": 40.0, "dr": 40.0, "tn": 40.0, "ae": 40.0, "sf": 40.0, "mn": 40.0 },
                "tiers": [{
                    "agentTier": "clb32",
                    "winRate": 0.90,
                    "avgTurns": 22.0,
                    "pureRotaryRate": 0.35,
                    "stallRotaryRate": 0.12
                }]
            }),
        ];

        let (summary, portfolio) =
            attach_live_solo_audience(&mut configs, 7.50, "mp-snapshot", 0.22);
        let s = summary.as_ref();
        assert!(s.is_some());
        if let Some(sum) = s {
            assert_eq!(sum.best_config_id, "cfg-tour");
            assert_eq!(sum.base_mp_bgg_source, "mp-snapshot");
            assert_eq!(sum.mode_count_scored, 3);
            assert!(sum.best_solo_bgg > 6.5);
            assert!(sum.combined_box_bgg > 3.0 && sum.combined_box_bgg < 9.5);
        }
        let p = portfolio.as_ref();
        assert!(p.is_some());
        if let Some(port) = p {
            assert_eq!(port.candidates_evaluated, 2);
            assert_eq!(port.best_single.config_id, "cfg-tour");
            assert!((port.pair_rules_overhead_bgg - DEFAULT_PAIR_RULES_OVERHEAD_BGG).abs() < 1e-6);
            let pair = port.best_pair.as_ref();
            assert!(pair.is_some());
            if let Some(bp) = pair {
                assert_ne!(bp.first_archetype, bp.second_archetype);
                assert_eq!(bp.first_config_id, "cfg-shadow");
                assert_eq!(bp.second_config_id, "cfg-tour");
                assert!(bp.pair_solo_bgg.is_finite());
                assert!(bp.pair_combined_box_bgg.is_finite());
                assert!(bp.pair_incremental_uplift.is_finite());
            }
        }
        assert!(configs[0].get("liveAudience").is_some());
        assert!(
            configs[2]["liveAudience"]["soloBgg"].as_f64()
                < configs[0]["liveAudience"]["soloBgg"].as_f64()
        );
        assert!(
            configs[2]["liveAudience"]["bounceFlags"]
                .as_array()
                .is_some_and(|flags| !flags.is_empty())
        );

        let (non_finite_sum, non_finite_port) =
            attach_live_solo_audience(&mut configs, f64::NAN, "fallback", f64::INFINITY);
        assert!(non_finite_sum.as_ref().is_some_and(|s| {
            (s.base_mp_bgg - DEFAULT_BASE_MP_BGG).abs() < 1e-6
                && (s.solo_voter_share - DEFAULT_SOLO_VOTER_SHARE).abs() < 1e-6
                && s.combined_box_bgg.is_finite()
        }));
        assert!(
            non_finite_port
                .as_ref()
                .is_some_and(|p| p.best_pair.is_some())
        );
    }
}
