//! Live Solo (1P) BGG audience scoring & shared-box uplift backed directly by
//! `lablife_audience::solo` (`evaluate_solo_mode_bgg`, `evaluate_shared_box_uplift`).

use lablife_audience::solo::{
    SharedBoxUplift, SoloAudienceResult, SoloModeProfile, evaluate_shared_box_uplift,
    evaluate_solo_mode_bgg,
};
use serde::Serialize;
use serde_json::Value;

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

/// Top-level shared-box portfolio summary returned on `GET /api/solo`.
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

fn archetype_narrative_hook(archetype: &str) -> f64 {
    match archetype {
        "shadow-hunt" => 0.80,
        "usurpers-wake" => 0.78,
        "the-other-you" => 0.76,
        "patron-tour" | "the-ferryman" => 0.72,
        "no-honor-among-thieves" => 0.74,
        "devils-arithmetic" => 0.70,
        _ => 0.65,
    }
}

fn archetype_weight(archetype: &str) -> f64 {
    match archetype {
        "patron-tour" => 1.85,
        "shadow-hunt" => 2.05,
        "the-other-you" => 2.10,
        "usurpers-wake" => 2.15,
        "no-honor-among-thieves" => 2.20,
        _ => 2.00,
    }
}

fn pick_primary_tier_json(tiers: &[Value]) -> Option<&Value> {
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

/// Evaluates one serialized solo config JSON object via `lablife_audience::solo`.
#[must_use]
pub fn evaluate_config_live_audience(
    config: &Value,
    base_mp_bgg: f64,
    solo_voter_share: f64,
) -> Option<LiveSoloAudienceEval> {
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

    let chips: Vec<&str> = config
        .get("commonAxes")
        .and_then(Value::as_array)
        .map_or_default(|arr| arr.iter().filter_map(Value::as_str).collect());

    let extra_rules_count = chips
        .iter()
        .filter(|c| {
            c.contains("Wake collapse")
                || c.contains("Erode")
                || c.contains("Restless Labyrinth")
                || c.contains("Sanctuary")
        })
        .count() as f64;

    let sk = get_f64(score, "sk", 50.0);
    let dr = get_f64(score, "dr", 50.0);
    let tn = get_f64(score, "tn", 50.0);
    let ae = get_f64(score, "ae", 50.0);
    let sf = get_f64(score, "sf", 50.0);
    let mn = get_f64(score, "mn", 50.0);

    let win_rate = primary
        .map_or(0.42, |t| get_f64(t, "winRate", 0.42))
        .clamp(0.0, 1.0);
    let avg_turns = primary
        .map_or(18.0, |t| get_f64(t, "avgTurns", 18.0))
        .clamp(6.0, 50.0);
    let pure_rotary = primary
        .map_or(0.0, |t| get_f64(t, "pureRotaryRate", 0.0))
        .clamp(0.0, 1.0);
    let stall_rotary = primary
        .map_or(0.0, |t| get_f64(t, "stallRotaryRate", 0.0))
        .clamp(0.0, 1.0);

    let exploit_gap = ((100.0 - ae) / 100.0).clamp(0.0, 1.0);
    let upkeep_friction = (0.08
        + 0.045 * extra_rules_count
        + 0.35 * pure_rotary
        + 0.85 * stall_rotary
        + 0.25 * exploit_gap)
        .clamp(0.0, 1.0);

    let profile = SoloModeProfile {
        mode_id: label.to_owned(),
        weight: archetype_weight(archetype),
        play_time_min: (avg_turns * 1.4).clamp(12.0, 55.0),
        teach_minutes: (2.4 + 0.45 * extra_rules_count).clamp(1.5, 6.0),
        win_rate,
        skill_lift: (sk / 100.0).clamp(0.0, 1.0),
        tension_score: (tn / 100.0).clamp(0.0, 1.0),
        agency_score: ((0.55 * mn + 0.45 * dr) / 100.0).clamp(0.0, 1.0),
        spatial_puzzle_depth: (sf / 100.0).clamp(0.0, 1.0),
        upkeep_friction,
        narrative_hook: archetype_narrative_hook(archetype),
        beat_your_own_score_only: false,
    };

    let safe_base_mp = if base_mp_bgg.is_finite() {
        base_mp_bgg
    } else {
        DEFAULT_BASE_MP_BGG
    };
    let safe_voter_share = if solo_voter_share.is_finite() {
        solo_voter_share
    } else {
        DEFAULT_SOLO_VOTER_SHARE
    };
    let solo_res: SoloAudienceResult = evaluate_solo_mode_bgg(&profile);
    let uplift: SharedBoxUplift =
        evaluate_shared_box_uplift(safe_base_mp, &solo_res, safe_voter_share);

    Some(LiveSoloAudienceEval {
        profile_tier,
        solo_bgg: solo_res.solo_bgg,
        solo_best_pct: solo_res.solo_best_pct,
        solo_rec_pct: solo_res.solo_rec_pct,
        solo_not_rec_pct: solo_res.solo_not_rec_pct,
        puzzle_tactician_bgg: solo_res.puzzle_tactician_bgg,
        brisk_lunchbreak_bgg: solo_res.brisk_lunchbreak_bgg,
        automa_skeptic_bgg: solo_res.automa_skeptic_bgg,
        bounce_flags: solo_res.bounce_flags,
        base_mp_bgg: uplift.base_mp_bgg,
        combined_box_bgg: uplift.combined_box_bgg,
        solo_uplift_delta: uplift.solo_uplift_delta,
        recommended_1p_on_box: uplift.recommended_1p_on_box,
    })
}

/// Attaches `liveAudience` to each config and returns the dataset-level `LiveSharedBoxSummary`
/// picking the highest-scoring non-control mode (falling back to control if none).
#[must_use]
pub fn attach_live_solo_audience(
    configs: &mut [Value],
    base_mp_bgg: f64,
    base_mp_bgg_source: &'static str,
    solo_voter_share: f64,
) -> Option<LiveSharedBoxSummary> {
    let safe_base_mp = if base_mp_bgg.is_finite() {
        base_mp_bgg
    } else {
        DEFAULT_BASE_MP_BGG
    };
    let safe_voter_share = if solo_voter_share.is_finite() {
        solo_voter_share
    } else {
        DEFAULT_SOLO_VOTER_SHARE
    };
    let mut scored_count = 0usize;
    let mut best_non_ctrl: Option<(f64, String, String, String, LiveSoloAudienceEval)> = None;
    let mut best_any: Option<(f64, String, String, String, LiveSoloAudienceEval)> = None;

    for cfg in configs.iter_mut() {
        let Some(eval) = evaluate_config_live_audience(cfg, safe_base_mp, safe_voter_share) else {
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

        if let Ok(live_val) = serde_json::to_value(&eval)
            && let Some(obj) = cfg.as_object_mut()
        {
            obj.insert("liveAudience".to_owned(), live_val);
        }

        let cand = (eval.solo_bgg, cfg_id, arch, label, eval);
        if !is_control && best_non_ctrl.as_ref().is_none_or(|b| cand.0 > b.0) {
            best_non_ctrl = Some(cand.clone());
        }
        if best_any.as_ref().is_none_or(|b| cand.0 > b.0) {
            best_any = Some(cand);
        }
    }

    let (_, best_config_id, best_archetype, best_label, best_eval) = best_non_ctrl.or(best_any)?;
    Some(LiveSharedBoxSummary {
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn live_solo_audience_scores_telemetry_and_shared_box_uplift() {
        let mut configs = vec![
            json!({
                "configId": "cfg-strong",
                "archetype": "shadow-hunt",
                "label": "shadow/strong",
                "isControl": false,
                "commonAxes": ["Open table", "Sanctuary"],
                "score": { "total": 88.6, "sk": 85.1, "dr": 84.9, "tn": 98.1, "ae": 89.1, "sf": 79.0, "mn": 94.8 },
                "tiers": [{
                    "agentTier": "az",
                    "winRate": 0.48,
                    "avgTurns": 15.0,
                    "pureRotaryRate": 0.12,
                    "stallRotaryRate": 0.01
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

        let summary = attach_live_solo_audience(&mut configs, 7.50, "mp-snapshot", 0.22);
        let s = summary.as_ref();
        assert!(s.is_some());
        if let Some(sum) = s {
            assert_eq!(sum.best_config_id, "cfg-strong");
            assert_eq!(sum.base_mp_bgg_source, "mp-snapshot");
            assert_eq!(sum.mode_count_scored, 2);
            assert!(sum.best_solo_bgg > 6.5);
            assert!(sum.combined_box_bgg > 3.0 && sum.combined_box_bgg < 9.5);
        }
        assert!(configs[0].get("liveAudience").is_some());
        assert!(
            configs[1]["liveAudience"]["soloBgg"].as_f64()
                < configs[0]["liveAudience"]["soloBgg"].as_f64()
        );
        assert!(
            configs[1]["liveAudience"]["bounceFlags"]
                .as_array()
                .is_some_and(|flags| !flags.is_empty())
        );

        let non_finite =
            attach_live_solo_audience(&mut configs, f64::NAN, "fallback", f64::INFINITY);
        assert!(non_finite.as_ref().is_some_and(|s| {
            (s.base_mp_bgg - DEFAULT_BASE_MP_BGG).abs() < 1e-6
                && (s.solo_voter_share - DEFAULT_SOLO_VOTER_SHARE).abs() < 1e-6
                && s.combined_box_bgg.is_finite()
        }));
    }
}
