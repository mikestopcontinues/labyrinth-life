//! Integration tests verifying `GET /api/overview` `releaseConvergence` assembly across
//! minimal hermetic fixtures, full synthetic confirm+bayes+roles+craft bundles, and live data.

use lablife_audience::RulesetAxes;
use lablife_lab::surrogate::format_opt_config_key;
use lablife_labd::api::overview::load_overview_data_cached;
use lablife_labd::cache::LabdCache;
use lablife_labd::config::LabdConfig;
use lablife_store::{SqliteConfigRow, SweepSqliteWriter};
use serde_json::{Value, json};
use std::error::Error;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

type TestResult = Result<(), Box<dyn Error>>;

fn write_json(path: &Path, val: &Value) -> TestResult {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(val)?)?;
    Ok(())
}

async fn minimal_mp_sqlite(db_path: &Path) -> TestResult {
    let base_axes = RulesetAxes {
        board: "open".to_owned(),
        turn_order: "choice".to_owned(),
        hazards: "physical-only".to_owned(),
        void_rule: "optional-swap".to_owned(),
        hazard_move: "ricochet".to_owned(),
        luck: "draw2-keep3".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        command: "hijack3".to_owned(),
        move_steps: "5".to_owned(),
        power_use: "optional".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        ..Default::default()
    };
    let key = format_opt_config_key(&base_axes);
    let row = SqliteConfigRow {
        key: key.clone(),
        id: "cfg-1".to_owned(),
        label: "Convergence Test".to_owned(),
        board: "open".to_owned(),
        turn_order: "choice".to_owned(),
        hazards: "physical-only".to_owned(),
        void_rule: "optional-swap".to_owned(),
        hazard_move: "ricochet".to_owned(),
        luck: "draw2-keep3".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        know_how_override: String::new(),
        command: "hijack3".to_owned(),
        deck_exhaustion: "reshuffle".to_owned(),
        target_seg: "opt".to_owned(),
        source: "measured",
        coherent: 1,
        ok_all: 1,
        joint_pareto_std: 1,
        avg_n: 24,
        eb246: 84.0,
        eb5: 84.0,
        raw_ai: 84.0,
        coalition: 7.45,
        joint_score: 84.5,
        joint_score_5p: 84.5,
        loss_pct: 6.0,
        ded: 0.0,
        teach_min: 7.0,
        acq_score: 0.5,
        tags_json: "[]".to_owned(),
        axes_json: serde_json::to_string(&base_axes)?,
        ai_json: json!({ "eb5": 84.0, "avgN": 24.0, "turns": 35.0, "p95": 58.0 }).to_string(),
        audience_summary_json: json!({
            "coalition": 7.45,
            "cqrBgg": 7.42,
            "cqr80": [7.0, 7.8],
            "cqr90": [6.8, 7.95],
            "probBgg750": 0.45,
            "probBgg785": 0.12,
            "bggNorm100": 75.0
        })
        .to_string(),
        bayes_json: json!({ "source": "measured" }).to_string(),
        detail_json: json!({
            "key": key,
            "cells": [{ "p": 2, "t": 24, "n": 24, "pm": 84.0, "ok": true }],
            "cohorts": [{ "id": "C5_chaos_allergic_euro_purists", "bgg": 5.2, "churn": 4.8 }]
        })
        .to_string(),
    };
    let mut writer = SweepSqliteWriter::open(db_path).await?;
    writer
        .publish_snapshot(
            &[("model", "test-model".to_owned())],
            &[row],
            &[],
            &[],
            false,
        )
        .await?;
    Ok(())
}

#[tokio::test]
async fn overview_emits_release_convergence_on_minimal_and_full_fixtures() -> TestResult {
    let dir = tempdir()?;
    let data = dir.path();
    minimal_mp_sqlite(&data.join("mp-sweep.sqlite")).await?;

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let cfg = LabdConfig {
        data_dir: data.to_path_buf(),
        audience_dir: data.join("audience"),
        solo_dir: data.to_path_buf(),
        repo_root,
        static_dir: None,
    };

    // 1. Minimal fixture: Multi Rules available, optional pillars cleanly unavailable.
    let cache = LabdCache::new();
    let minimal = load_overview_data_cached(&cfg, &cache, None).await?;
    let rc_min = minimal
        .get("releaseConvergence")
        .and_then(Value::as_object)
        .ok_or("expected releaseConvergence on minimal fixture")?;
    assert!(
        rc_min
            .get("expectedBoxBgg")
            .and_then(Value::as_f64)
            .is_some()
    );
    let min_pillars = rc_min["pillars"]
        .as_array()
        .ok_or("missing pillars array")?;
    assert_eq!(min_pillars.len(), 4);
    assert_eq!(min_pillars[0]["available"], json!(true));
    assert_eq!(min_pillars[1]["available"], json!(false));
    assert_eq!(min_pillars[2]["available"], json!(false));
    assert_eq!(min_pillars[3]["available"], json!(false));

    // 2. Full fixture: confirm summary + bayes status + roles audit + human PPI + craft audits.
    write_json(
        &data.join("solo-confirm-v1-per-seed/summary.json"),
        &json!({
            "complete": true,
            "gamesPerTier": 192,
            "soloVoterShare": 0.22,
            "entries": [
                {
                    "entryId": "auditor-2",
                    "group": "finalist",
                    "configId": "uw-test-1",
                    "archetype": "usurpers-wake",
                    "soloBgg": 7.62,
                    "passPhase0": true
                }
            ]
        }),
    )?;
    std::fs::write(
        data.join("solo-confirm-v1-per-seed/per_seed.jsonl"),
        [
            json!({"entryId":"auditor-2","tier":"exp128","ablation":null,"won":false,"defeatReason":"RivalBeatTarget"}),
            json!({"entryId":"auditor-2","tier":"exp128","ablation":null,"won":false,"defeatReason":"DeckExhausted"}),
            json!({"entryId":"auditor-2","tier":"exp128","ablation":null,"won":false,"defeatReason":"DeckExhausted"}),
            json!({"entryId":"auditor-2","tier":"exp128","ablation":null,"won":false,"defeatReason":"DeckExhausted"}),
            json!({"entryId":"auditor-2","tier":"exp128","ablation":null,"won":false,"defeatReason":"DeckExhausted"}),
        ]
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n"),
    )?;

    write_json(
        &data.join("solo-bayes-status.json"),
        &json!({
            "portfolio": {
                "soloVoterShare": 0.22,
                "pairRulesOverheadBgg": 0.06,
                "bestSingle": {
                    "configId": "uw-test-1",
                    "archetype": "usurpers-wake",
                    "audience": { "soloBgg": 7.60, "soloNotRecPct": 9.5 }
                },
                "bestPair": {
                    "firstConfigId": "uw-test-1",
                    "firstArchetype": "usurpers-wake",
                    "secondConfigId": "pt-test-1",
                    "secondArchetype": "patron-tour",
                    "envelopeSoloBgg": 7.72,
                    "pairRulesOverheadBgg": 0.06
                }
            }
        }),
    )?;
    write_json(
        &data.join("audience/all-120-roles-deck-audit.json"),
        &json!({
            "summary": { "consensusIterateCount": 1 },
            "ranked120": [
                { "deckComposite100": 80.0, "tier": "top_classic" },
                { "deckComposite100": 40.0, "tier": "consensus_iterate" }
            ]
        }),
    )?;
    write_json(
        &data.join("audience/working-baseline-v1-audit.json"),
        &json!({ "workingBaselineObjective": { "totalObjective100": 73.9 } }),
    )?;
    write_json(
        &data.join("audience/human-2rater-ppi-calibration-study.json"),
        &json!({
            "ppiSummary": {
                "totalRatingsCount": 240,
                "overallHumanModelPairwiseConcordancePct": 42.78,
                "raters": [
                    { "ratingsCount": 120, "meanRating1To5": 2.66 },
                    { "ratingsCount": 120, "meanRating1To5": 2.53 }
                ]
            }
        }),
    )?;
    write_json(
        &data.join("audience/icon-system-audit.json"),
        &json!({
            "totalGlyphs": 16,
            "minWcagBlackContrastAcross16Colors": 11.17,
            "maxPairwiseRotationalIou": 0.72,
            "pairsAbovePoint60Threshold": 5,
            "maxCvdCollisionPairRotationalIou": 0.57
        }),
    )?;
    write_json(
        &data.join("audience/visual-legibility-audit.json"),
        &json!({
            "cvdAudits": [
                { "mode": "normal", "pairsUnder6Indistinguishable": 0 },
                { "mode": "deuteranopia", "pairsUnder6Indistinguishable": 15 },
                { "mode": "protanopia", "pairsUnder6Indistinguishable": 10 }
            ],
            "typographyAudit": {
                "rolesWith4PlusLines": 34,
                "linesExceedingSafeHexChord": 26,
                "powerBlurbBelowSnellen2020Limit": true,
                "table4To6PlayerRedGreenCvdIncidencePct": 26.6
            }
        }),
    )?;

    let full = load_overview_data_cached(&cfg, &cache, None).await?;
    let rc_full = &full["releaseConvergence"];
    let pillars = rc_full["pillars"]
        .as_array()
        .ok_or("missing full pillars array")?;
    assert!(pillars.iter().all(|p| p["available"] == json!(true)));
    // Internal Set-Fit totalObjective100 must NEVER be fed into external deckObjective100 scale.
    assert_eq!(pillars[2]["bggContribution"], json!(0.0));
    // Confirm summary (192 deals) yields EmpiricalModel audit provenance on Solo.
    assert_eq!(pillars[1]["auditEvidenceTier"], json!("empirical_model"));
    assert_eq!(pillars[1]["bggEvidenceTier"], json!("modeled_assumption"));
    // RivalBeatTarget share (1/5 = 20%) surfaces thematic defeat gap on usurpers-wake.
    let gaps = rc_full["gaps"].as_array().ok_or("missing gaps array")?;
    assert!(
        gaps.iter()
            .any(|g| g["id"] == json!("solo_thematic_defeat_gap"))
    );
    assert!(
        gaps.iter()
            .any(|g| g["id"] == json!("role_concordance_low"))
    );
    assert!(gaps.iter().any(|g| g["id"] == json!("craft_cvd")));
    Ok(())
}

#[tokio::test]
async fn overview_live_data_dir_populates_valid_release_convergence_when_present() -> TestResult {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let real_cfg = LabdConfig::from_env(None, repo_root, None);
    if !real_cfg.data_dir.join("mp-sweep.sqlite").exists() {
        return Ok(());
    }
    let cache = LabdCache::new();
    let payload = load_overview_data_cached(&real_cfg, &cache, None).await?;
    let rc = payload
        .get("releaseConvergence")
        .ok_or("live overview missing releaseConvergence")?;
    assert!(rc.get("expectedBoxBgg").and_then(Value::as_f64).is_some());
    assert!(
        rc.get("contributions")
            .and_then(Value::as_array)
            .is_some_and(|a| a.len() >= 3)
    );
    // Role delta stays honestly 0.0 when deckObjective100 is absent (never conflating Set-Fit /100).
    let role_pillar = rc["pillars"]
        .as_array()
        .and_then(|arr| arr.iter().find(|p| p["pillar"] == json!("role_deck")))
        .ok_or("missing role_deck pillar")?;
    assert_eq!(role_pillar["bggContribution"], json!(0.0));
    Ok(())
}
