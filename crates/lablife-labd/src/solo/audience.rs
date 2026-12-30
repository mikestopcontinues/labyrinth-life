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

/// Search tiers strictly outrank 0-sim policy-only priors (`exp128`/`clb32` > `pol`).
const TIER_PREFERENCE: &[&str] = &["az", "exp128", "clb32", "pol", "grd", "rnd"];
/// Neutral `SF`/`MN` placeholders for screened-only (`!az && !exp128`) rows matching `lablife-solo-train`.
const SCREEN_AUDIENCE_SF_PLACEHOLDER: f64 = 75.0;
const SCREEN_AUDIENCE_MN_PLACEHOLDER: f64 = 65.0;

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

fn bool_is_true(obj: &serde_json::Map<String, Value>, key: &str) -> bool {
    obj.get(key).and_then(Value::as_bool) == Some(true)
}

fn str_not_none(obj: &serde_json::Map<String, Value>, key: &str) -> bool {
    obj.get(key)
        .and_then(Value::as_str)
        .is_some_and(|s| s != "none" && !s.is_empty())
}

/// Counts active common + archetype optional rules directly from `config_json`,
/// matching `lablife-solo-train`'s Research-Critic-synchronized rule complexity contract.
#[must_use]
pub fn extra_rules_count_from_config_json(archetype: &str, config_json: &str) -> Option<usize> {
    let parsed: Value = serde_json::from_str(config_json).ok()?;
    let root = parsed.as_object()?;
    let mut count = 0usize;
    if let Some(common) = root.get("common").and_then(Value::as_object) {
        if str_not_none(common, "erosion") {
            count += 1;
        }
        if bool_is_true(common, "restless_labyrinth") {
            count += 1;
        }
        if common.get("defense_slot").and_then(Value::as_str) == Some("sanctuary") {
            count += 1;
        }
    }
    if let Some(arch) = root.get("archetype").and_then(Value::as_object) {
        match archetype {
            "shadow-hunt" => {
                if bool_is_true(arch, "stalker_stun_on_match") {
                    count += 1;
                }
                if bool_is_true(arch, "gaze_dare") {
                    count += 1;
                }
                if bool_is_true(arch, "dare_bonus") {
                    count += 1;
                }
            }
            "usurpers-wake" => {
                if str_not_none(arch, "obsession") {
                    count += 1;
                }
                if bool_is_true(arch, "auditor_spotlight") {
                    count += 1;
                }
                if let Some(coup) = arch.get("coup") {
                    let active = coup
                        .as_str()
                        .map_or_else(|| coup.is_object(), |s| s != "none" && !s.is_empty());
                    if active {
                        count += 1;
                    }
                }
            }
            "the-other-you" => {
                if bool_is_true(arch, "muse_on_bank") {
                    count += 1;
                }
                if bool_is_true(arch, "mentor_persona") {
                    count += 1;
                }
                if bool_is_true(arch, "spent_reunion") {
                    count += 1;
                }
                if arch
                    .get("zero_death_burn_cards")
                    .and_then(Value::as_i64)
                    .is_some_and(|n| n > 0)
                {
                    count += 1;
                }
            }
            "patron-tour" => {
                if bool_is_true(arch, "taste_persona") {
                    count += 1;
                }
                if bool_is_true(arch, "diva_selfie") {
                    count += 1;
                }
                if arch.get("scoring").and_then(Value::as_str) == Some("dual-lens") {
                    count += 1;
                }
            }
            _ => {}
        }
    }
    Some(count)
}

fn fallback_extra_rules_from_chips(config: &Value) -> usize {
    config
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
        })
}

fn evaluate_config_live_audience_with_result(
    config: &Value,
    config_json: Option<&str>,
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

    // Prefer human-calibrated clb32 winRate for SoloEvalProfileInput's 0.42 sweet spot.
    let clb32 = tiers
        .iter()
        .find(|t| t.get("agentTier").and_then(Value::as_str) == Some("clb32"));
    let extra_rules_count = config_json
        .and_then(|raw| extra_rules_count_from_config_json(archetype, raw))
        .unwrap_or_else(|| fallback_extra_rules_from_chips(config));

    let has_high_tier = tiers.iter().any(|t| {
        matches!(
            t.get("agentTier").and_then(Value::as_str),
            Some("az" | "exp128")
        )
    });
    let raw_sf = get_f64(score, "sf", 50.0);
    let raw_mn = get_f64(score, "mn", 50.0);
    let (sf, mn) = if !has_high_tier && raw_sf == 0.0 && raw_mn == 0.0 {
        (
            SCREEN_AUDIENCE_SF_PLACEHOLDER,
            SCREEN_AUDIENCE_MN_PLACEHOLDER,
        )
    } else {
        (raw_sf, raw_mn)
    };

    let input = SoloEvalProfileInput {
        archetype: archetype.to_owned(),
        label: label.to_owned(),
        sk: get_f64(score, "sk", 50.0),
        dr: get_f64(score, "dr", 50.0),
        tn: get_f64(score, "tn", 50.0),
        ae: get_f64(score, "ae", 50.0),
        sf,
        mn,
        win_rate: clb32
            .or(primary)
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
    config_json: Option<&str>,
    base_mp_bgg: f64,
    solo_voter_share: f64,
) -> Option<LiveSoloAudienceEval> {
    evaluate_config_live_audience_with_result(config, config_json, base_mp_bgg, solo_voter_share)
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

fn should_replace_best(
    prev: Option<&(f64, String, String, String, LiveSoloAudienceEval)>,
    cand: &(f64, String, String, String, LiveSoloAudienceEval),
) -> bool {
    match prev {
        None => true,
        Some(b) => {
            let ord = cand.0.total_cmp(&b.0);
            ord.is_gt() || (ord.is_eq() && cand.1 < b.1)
        }
    }
}

/// Attaches `liveAudience` to each config and returns both the dataset-level
/// [`LiveSharedBoxSummary`] and the 1-mode vs. 2-mode [`LiveSharedBoxPortfolio`]
/// evaluated across all scored non-control configs.
#[must_use]
pub fn attach_live_solo_audience<S: std::hash::BuildHasher>(
    configs: &mut [Value],
    config_jsons: &HashMap<String, String, S>,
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
        let cfg_id = cfg
            .get("configId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let raw_json = config_jsons.get(&cfg_id).map(String::as_str);
        let Some((eval, audience)) = evaluate_config_live_audience_with_result(
            cfg,
            raw_json,
            safe_base_mp,
            safe_voter_share,
        ) else {
            continue;
        };
        scored_count += 1;
        let is_control = cfg
            .get("isControl")
            .and_then(Value::as_bool)
            .unwrap_or(false);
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
        if !is_control && should_replace_best(best_non_ctrl.as_ref(), &cand) {
            best_non_ctrl = Some(cand.clone());
        }
        if should_replace_best(best_any.as_ref(), &cand) {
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
#[path = "audience_tests.rs"]
mod tests;
