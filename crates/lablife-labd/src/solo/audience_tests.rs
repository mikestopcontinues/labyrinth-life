use super::*;
use serde_json::json;

#[test]
fn tier_preference_ranks_search_above_pol_and_uses_clb32_win_rate_and_extra_rules() {
    let tiers = vec![
        json!({ "agentTier": "pol", "winRate": 0.05, "avgTurns": 40.0 }),
        json!({ "agentTier": "clb32", "winRate": 0.42, "avgTurns": 18.0 }),
        json!({ "agentTier": "exp128", "winRate": 0.78, "avgTurns": 20.0 }),
    ];
    assert_eq!(
        pick_primary_tier_json(&tiers).and_then(|t| t.get("agentTier").and_then(Value::as_str)),
        Some("exp128")
    );

    let pol_only = vec![
        json!({ "agentTier": "pol", "winRate": 0.10 }),
        json!({ "agentTier": "clb32", "winRate": 0.42 }),
    ];
    assert_eq!(
        pick_primary_tier_json(&pol_only).and_then(|t| t.get("agentTier").and_then(Value::as_str)),
        Some("clb32")
    );

    // Verify extra rules count across common + all 4 archetypes
    assert_eq!(
        extra_rules_count_from_config_json(
            "shadow-hunt",
            r#"{"common":{"erosion":"wake-collapse","restless_labyrinth":true,"defense_slot":"sanctuary"},"archetype":{"stalker_stun_on_match":true,"gaze_dare":true,"dare_bonus":false}}"#
        ),
        Some(5)
    );
    assert_eq!(
        extra_rules_count_from_config_json(
            "usurpers-wake",
            r#"{"common":{"erosion":"none","restless_labyrinth":false,"defense_slot":"know-how"},"archetype":{"obsession":"fixed-redirect","auditor_spotlight":true,"coup":{"simple-coup":{"target":10}}}}"#
        ),
        Some(3)
    );
    assert_eq!(
        extra_rules_count_from_config_json(
            "the-other-you",
            r#"{"common":{"erosion":"none","restless_labyrinth":false,"defense_slot":"know-how"},"archetype":{"muse_on_bank":true,"mentor_persona":false,"spent_reunion":true,"zero_death_burn_cards":1}}"#
        ),
        Some(3)
    );
    assert_eq!(
        extra_rules_count_from_config_json(
            "patron-tour",
            r#"{"common":{"erosion":"none","restless_labyrinth":false,"defense_slot":"know-how"},"archetype":{"taste_persona":true,"diva_selfie":false,"scoring":"dual-lens"}}"#
        ),
        Some(2)
    );

    // clb32 winRate (0.42) drives solo_bgg rather than exp128 winRate (0.85)
    let cfg_with_clb = json!({
        "configId": "c-clb", "archetype": "shadow-hunt", "label": "sh/clb", "isControl": false,
        "commonAxes": ["Open table"],
        "score": { "total": 80.0, "sk": 80.0, "dr": 80.0, "tn": 80.0, "ae": 80.0, "sf": 80.0, "mn": 80.0 },
        "tiers": [
            { "agentTier": "clb32", "winRate": 0.42, "avgTurns": 20.0, "pureRotaryRate": 0.0, "stallRotaryRate": 0.0 },
            { "agentTier": "exp128", "winRate": 0.85, "avgTurns": 20.0, "pureRotaryRate": 0.0, "stallRotaryRate": 0.0 }
        ]
    });
    let cfg_no_clb = json!({
        "configId": "c-no-clb", "archetype": "shadow-hunt", "label": "sh/noclb", "isControl": false,
        "commonAxes": ["Open table"],
        "score": { "total": 80.0, "sk": 80.0, "dr": 80.0, "tn": 80.0, "ae": 80.0, "sf": 80.0, "mn": 80.0 },
        "tiers": [
            { "agentTier": "exp128", "winRate": 0.85, "avgTurns": 20.0, "pureRotaryRate": 0.0, "stallRotaryRate": 0.0 }
        ]
    });
    let ev_clb = evaluate_config_live_audience(&cfg_with_clb, None, 7.40, 0.22);
    let ev_no_clb = evaluate_config_live_audience(&cfg_no_clb, None, 7.40, 0.22);
    assert!(
        ev_clb
            .zip(ev_no_clb)
            .is_some_and(|(a, b)| a.solo_bgg > b.solo_bgg)
    );

    // Screened-only (!az && !exp128) rows with sf=0, mn=0 substitute neutral 75/65 placeholders
    let cfg_screened = json!({
        "configId": "c-scr", "archetype": "shadow-hunt", "label": "sh/scr", "isControl": false,
        "commonAxes": [],
        "score": { "total": 72.0, "sk": 78.0, "dr": 74.0, "tn": 80.0, "ae": 82.0, "sf": 0.0, "mn": 0.0 },
        "tiers": [
            { "agentTier": "clb32", "winRate": 0.42, "avgTurns": 18.0, "pureRotaryRate": 0.0, "stallRotaryRate": 0.0 }
        ]
    });
    let cfg_explicit_neutral = json!({
        "configId": "c-neu", "archetype": "shadow-hunt", "label": "sh/scr", "isControl": false,
        "commonAxes": [],
        "score": { "total": 72.0, "sk": 78.0, "dr": 74.0, "tn": 80.0, "ae": 82.0, "sf": 75.0, "mn": 65.0 },
        "tiers": [
            { "agentTier": "clb32", "winRate": 0.42, "avgTurns": 18.0, "pureRotaryRate": 0.0, "stallRotaryRate": 0.0 }
        ]
    });
    let ev_scr = evaluate_config_live_audience(&cfg_screened, None, 7.40, 0.22);
    let ev_neu = evaluate_config_live_audience(&cfg_explicit_neutral, None, 7.40, 0.22);
    assert_eq!(
        ev_scr.as_ref().map(|e| e.solo_bgg),
        ev_neu.as_ref().map(|e| e.solo_bgg)
    );
}

#[test]
fn live_solo_audience_and_portfolio_score_canonical_profile_and_tiebreak_lexicographically() {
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
    let empty_jsons: HashMap<String, String> = HashMap::new();

    let (summary, portfolio) =
        attach_live_solo_audience(&mut configs, &empty_jsons, 7.50, "mp-snapshot", 0.22);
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
    assert!(
        configs[2]["liveAudience"]["soloBgg"].as_f64()
            < configs[0]["liveAudience"]["soloBgg"].as_f64()
    );
    assert!(
        configs[2]["liveAudience"]["bounceFlags"]
            .as_array()
            .is_some_and(|flags| !flags.is_empty())
    );

    // Lexicographic config_id tie-break matches try_evaluate_shared_box_portfolio
    let mut tied = vec![
        json!({
            "configId": "cfg-z", "archetype": "shadow-hunt", "label": "z", "isControl": false,
            "commonAxes": [], "score": { "total": 80.0, "sk": 80.0, "dr": 80.0, "tn": 80.0, "ae": 80.0, "sf": 80.0, "mn": 80.0 },
            "tiers": [{ "agentTier": "clb32", "winRate": 0.42, "avgTurns": 18.0, "pureRotaryRate": 0.0, "stallRotaryRate": 0.0 }]
        }),
        json!({
            "configId": "cfg-a", "archetype": "shadow-hunt", "label": "a", "isControl": false,
            "commonAxes": [], "score": { "total": 80.0, "sk": 80.0, "dr": 80.0, "tn": 80.0, "ae": 80.0, "sf": 80.0, "mn": 80.0 },
            "tiers": [{ "agentTier": "clb32", "winRate": 0.42, "avgTurns": 18.0, "pureRotaryRate": 0.0, "stallRotaryRate": 0.0 }]
        }),
    ];
    let (tied_sum, tied_port) =
        attach_live_solo_audience(&mut tied, &empty_jsons, 7.40, "fallback", 0.22);
    assert_eq!(
        tied_sum.as_ref().map(|x| x.best_config_id.as_str()),
        Some("cfg-a")
    );
    assert_eq!(
        tied_port.as_ref().map(|x| x.best_single.config_id.as_str()),
        Some("cfg-a")
    );

    let (non_finite_sum, non_finite_port) = attach_live_solo_audience(
        &mut configs,
        &empty_jsons,
        f64::NAN,
        "fallback",
        f64::INFINITY,
    );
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
