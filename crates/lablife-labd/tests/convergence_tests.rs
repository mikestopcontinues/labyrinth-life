//! Integration tests verifying `GET /api/overview` `releaseConvergence` assembly across
//! minimal hermetic fixtures, full synthetic confirm+bayes+roles+craft bundles, and live data.

use lablife_audience::RulesetAxes;
use lablife_lab::surrogate::format_opt_config_key;
use lablife_labd::api::overview::{load_overview_data_cached, load_overview_data_for_key_cached};
use lablife_labd::cache::LabdCache;
use lablife_labd::config::LabdConfig;
use lablife_labd::manifest::load_manifest_cached;
use lablife_store::{SqliteConfigRow, SweepSqliteReader, SweepSqliteWriter};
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
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    };
    let key = format_opt_config_key(&base_axes);
    let row = SqliteConfigRow {
        key: key.clone(),
        id: "cfg-1".to_owned(),
        label: "Convergence Test".to_owned(),
        board: "open".to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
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
        solo_cosmo_host: None,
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
                { "mode": "protanopia", "pairsUnder6Indistinguishable": 10 },
                { "mode": "tritanopia", "pairsUnder6Indistinguishable": 6 }
            ],
            "typographyAudit": {
                "rolesWith4PlusLines": 34,
                "powerTitleArcminutesTilted": 5.3401,
                "roleArcminutesTilted": 5.2539,
                "powerBlurbXHeightMm": 1.2765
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
    assert!(gaps.iter().any(|g| g["id"] == json!("craft_severe_rg_cvd")));
    assert!(gaps.iter().all(|g| g["id"] != json!("craft_icon_iou")));
    assert!(gaps.iter().all(|g| g["id"] != json!("craft_snellen")));
    assert!(gaps.iter().all(|g| g["id"] != json!("craft_role_chord")));
    Ok(())
}

#[tokio::test]
async fn overview_live_data_dir_populates_valid_release_convergence_when_present() -> TestResult {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let real_cfg = LabdConfig::from_env(None, repo_root, None);
    let mp_db = real_cfg.data_dir.join("mp-sweep.sqlite");
    if !mp_db.exists() {
        return Ok(());
    }
    let cache = LabdCache::new();
    let payload = load_overview_data_cached(&real_cfg, &cache, None).await?;
    let rc = payload
        .get("releaseConvergence")
        .ok_or("live overview missing releaseConvergence")?;
    if let Err(err) = SweepSqliteReader::open_read_only(&mp_db).await {
        if err.to_string().contains("incompatible MP sweep DB") {
            // Transition guard: pre-v13 DBs must degrade gracefully without fabricating BGG projections.
            assert!(rc.get("expectedBoxBgg").is_none_or(Value::is_null));
            return Ok(());
        }
        return Err(err.into());
    }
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
    // Visual craft drag must reflect population-weighted residual friction (not distorted -0.123 BGG).
    let craft_pillar = rc["pillars"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|p| p["pillar"] == json!("visual_print_craft"))
        })
        .ok_or("missing visual_print_craft pillar")?;
    let craft_drag = craft_pillar["bggContribution"]
        .as_f64()
        .ok_or("craft bggContribution")?;
    assert!(
        (-0.015..=0.0).contains(&craft_drag),
        "unexpected live craft drag {craft_drag}"
    );
    Ok(())
}

fn build_row(board: &str, cqr_bgg: f64, label: &str) -> Result<SqliteConfigRow, Box<dyn Error>> {
    let axes = RulesetAxes {
        board: board.to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        ..Default::default()
    };
    let key = format_opt_config_key(&axes);
    Ok(SqliteConfigRow {
        key: key.clone(),
        id: format!("cfg-{board}"),
        label: label.to_owned(),
        board: board.to_owned(),
        hazard_move: "ricochet".to_owned(),
        fresh_hex: "once-per-turn".to_owned(),
        goal_swap: "draw2-pick1".to_owned(),
        sanctuary_slot: "know-how".to_owned(),
        sanctuary_mode: "self-or-perim".to_owned(),
        luck: "draw2-keep3".to_owned(),
        philosophy_mode: "discard-blind-top".to_owned(),
        command: "hijack3".to_owned(),
        stealth_mode: "white-only".to_owned(),
        charm_mode: "flip-only".to_owned(),
        chapters_mode: "off".to_owned(),
        side_hustle_mode: "off".to_owned(),
        greed_reinvention: "off".to_owned(),
        target_seg: "opt".to_owned(),
        source: "measured",
        coherent: 1,
        ok_all: 1,
        joint_pareto_std: 1,
        avg_n: 24,
        eb246: 84.0,
        eb5: 84.0,
        raw_ai: 84.0,
        coalition: cqr_bgg,
        joint_score: 84.5,
        joint_score_5p: 84.5,
        loss_pct: 6.0,
        ded: 0.0,
        teach_min: 7.0,
        acq_score: 0.5,
        tags_json: "[]".to_owned(),
        axes_json: serde_json::to_string(&axes)?,
        ai_json: json!({ "eb5": 84.0, "avgN": 24.0, "turns": 35.0, "p95": 58.0 }).to_string(),
        audience_summary_json: json!({
            "coalition": cqr_bgg,
            "cqrBgg": cqr_bgg,
            "cqr80": [cqr_bgg - 0.3, cqr_bgg + 0.3],
            "cqr90": [cqr_bgg - 0.5, cqr_bgg + 0.5],
            "probBgg750": 0.45,
            "probBgg785": 0.12,
            "bggNorm100": 75.0
        })
        .to_string(),
        bayes_json: json!({ "source": "measured" }).to_string(),
        detail_json: json!({
            "key": key,
            "cells": [{ "p": 2, "t": 24, "n": 24, "pm": 84.0, "ok": true }],
            "cohorts": []
        })
        .to_string(),
    })
}

#[tokio::test]
async fn manifest_overview_screen_fingerprint_tracks_convergence_files() -> TestResult {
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
        solo_cosmo_host: None,
    };
    let cache = LabdCache::new();

    let ov_fp = |m: &Value| -> String {
        m["screens"]["overview"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let fp0 = ov_fp(&load_manifest_cached(&cfg, &cache, false).await);

    write_json(
        &data.join("solo-confirm-v1-per-seed/summary.json"),
        &json!({ "complete": true, "gamesPerTier": 192, "entries": [] }),
    )?;
    let fp1 = ov_fp(&load_manifest_cached(&cfg, &cache, false).await);
    assert_ne!(fp0, fp1, "solo-confirm summary must bump screens.overview");

    write_json(
        &data.join("audience/human-2rater-ppi-calibration-study.json"),
        &json!({ "ppiSummary": { "totalRatingsCount": 240 } }),
    )?;
    let fp2 = ov_fp(&load_manifest_cached(&cfg, &cache, false).await);
    assert_ne!(
        fp1, fp2,
        "human-2rater PPI study must bump screens.overview"
    );

    write_json(
        &data.join("audience/icon-system-audit.json"),
        &json!({ "totalGlyphs": 16, "pairsAbovePoint60Threshold": 5 }),
    )?;
    let fp3 = ov_fp(&load_manifest_cached(&cfg, &cache, false).await);
    assert_ne!(fp2, fp3, "icon-system-audit must bump screens.overview");
    Ok(())
}

#[tokio::test]
async fn overview_config_key_selects_candidate_and_falls_back_on_unknown_or_empty() -> TestResult {
    let dir = tempdir()?;
    let data = dir.path();
    let row_open = build_row("open", 7.60, "Open")?;
    let row_pm18 = build_row("pm18", 7.12, "PM18")?;
    let open_key = row_open.key.clone();
    let pm18_key = row_pm18.key.clone();

    let mut writer = SweepSqliteWriter::open(&data.join("mp-sweep.sqlite")).await?;
    writer
        .publish_snapshot(
            &[("model", "test-model".to_owned())],
            &[row_open, row_pm18],
            &[],
            &[],
            false,
        )
        .await?;

    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let cfg = LabdConfig {
        data_dir: data.to_path_buf(),
        audience_dir: data.join("audience"),
        solo_dir: data.to_path_buf(),
        repo_root: repo_root.clone(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let cache = LabdCache::new();

    let default_ov = load_overview_data_for_key_cached(&cfg, &cache, None, None).await?;
    let second_ov = load_overview_data_for_key_cached(&cfg, &cache, None, Some(&pm18_key)).await?;
    let bogus_ov =
        load_overview_data_for_key_cached(&cfg, &cache, None, Some("bogus-missing-key")).await?;

    assert_eq!(default_ov["convergenceConfigKey"], json!(open_key));
    assert_eq!(second_ov["convergenceConfigKey"], json!(pm18_key));
    assert_eq!(bogus_ov["convergenceConfigKey"], json!(open_key));

    let def_bgg = default_ov["releaseConvergence"]["expectedBoxBgg"]
        .as_f64()
        .ok_or("default expectedBoxBgg")?;
    let sec_bgg = second_ov["releaseConvergence"]["expectedBoxBgg"]
        .as_f64()
        .ok_or("second expectedBoxBgg")?;
    let bogus_bgg = bogus_ov["releaseConvergence"]["expectedBoxBgg"]
        .as_f64()
        .ok_or("bogus expectedBoxBgg")?;
    assert!(
        (def_bgg - sec_bgg).abs() > 0.3,
        "expected different BGG for pm18 vs open"
    );
    assert!(
        (def_bgg - bogus_bgg).abs() < 1e-6,
        "bogus key must match default"
    );

    // Empty MP candidates snapshot returns releaseConvergence: null cleanly.
    let empty_dir = tempdir()?;
    let mut empty_writer =
        SweepSqliteWriter::open(&empty_dir.path().join("mp-sweep.sqlite")).await?;
    empty_writer
        .publish_snapshot(&[("model", "empty".to_owned())], &[], &[], &[], false)
        .await?;
    let empty_cfg = LabdConfig {
        data_dir: empty_dir.path().to_path_buf(),
        audience_dir: empty_dir.path().join("audience"),
        solo_dir: empty_dir.path().to_path_buf(),
        repo_root,
        static_dir: None,
        solo_cosmo_host: None,
    };
    let empty_ov = load_overview_data_cached(&empty_cfg, &LabdCache::new(), None).await?;
    assert!(empty_ov["releaseConvergence"].is_null());
    Ok(())
}

#[tokio::test]
async fn missing_base_roles_abstains_from_zero_clip_readiness_credit() -> TestResult {
    let dir = tempdir()?;
    let data = dir.path();
    minimal_mp_sqlite(&data.join("mp-sweep.sqlite")).await?;
    write_json(
        &data.join("audience/icon-system-audit.json"),
        &json!({
            "totalGlyphs": 16,
            "minWcagBlackContrastAcross16Colors": 11.17
        }),
    )?;
    write_json(
        &data.join("audience/visual-legibility-audit.json"),
        &json!({
            "cvdAudits": [
                { "mode": "normal", "pairsUnder6Indistinguishable": 0 },
                { "mode": "deuteranopia", "pairsUnder6Indistinguishable": 0 },
                { "mode": "protanopia", "pairsUnder6Indistinguishable": 0 }
            ],
            "typographyAudit": {
                "rolesWith4PlusLines": 0,
                "powerTitleArcminutesTilted": 5.3401,
                "roleArcminutesTilted": 5.2539,
                "powerBlurbXHeightMm": 1.2765
            }
        }),
    )?;
    // repo_root points to tempdir with NO data/roles/base.json.
    let cfg = LabdConfig {
        data_dir: data.to_path_buf(),
        audience_dir: data.join("audience"),
        solo_dir: data.to_path_buf(),
        repo_root: data.to_path_buf(),
        static_dir: None,
        solo_cosmo_host: None,
    };
    let ov = load_overview_data_cached(&cfg, &LabdCache::new(), None).await?;
    let rc = &ov["releaseConvergence"];
    let craft = rc["pillars"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|p| p["pillar"] == json!("visual_print_craft"))
        })
        .ok_or("missing visual_print_craft pillar")?;
    // Only geometry (25%) + WCAG/normal-vision (20%) = 45.0%, NOT 55.0%.
    assert_eq!(craft["currentValue"], json!(45.0));
    assert!(
        rc["gaps"]
            .as_array()
            .is_some_and(|gaps| gaps.iter().all(|g| g["id"] != json!("craft_hard_clipping")))
    );
    Ok(())
}

#[test]
fn enrich_record_with_cqr_refreshes_catalog_exec_and_joint_score() -> TestResult {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let model = lablife_audience::load_cqr_model_v3(
        &repo_root.join("data/audience/bgg-cqr-runtime-model.json"),
    )?;
    let axes = RulesetAxes {
        board: "open".into(),
        hazard_move: "stop".into(),
        fresh_hex: "once-per-turn".into(),
        goal_swap: "draw2-pick1".into(),
        sanctuary_slot: "know-how".into(),
        sanctuary_mode: "self-or-perim".into(),
        luck: "draw2-keep3".into(),
        philosophy_mode: "discard-blind-top".into(),
        command: "hijack3".into(),
        stealth_mode: "white-only".into(),
        charm_mode: "flip-only".into(),
        chapters_mode: "off".into(),
        side_hustle_mode: "off".into(),
        greed_reinvention: "off".into(),
        ..Default::default()
    };
    let mut rec = json!({
        "key": format_opt_config_key(&axes), "id": "cfg-stale-cqr", "label": "stale",
        "tags": [], "axes": axes, "coherent": true, "okAll": true, "cellCount": 4,
        "ai": { "eb246": 80.0, "eb5": 84.0, "avgN": 24.0, "skill": 85.0, "pacing": 98.0,
                "arc": 86.0, "fairness": 86.0, "turns": 38.0, "p95": 62.0, "sdPct": 0.4,
                "lossPct": 7.5, "ded": 0.0, "vl": 0.2, "scoringRate": 0.62 },
        "audience": { "coalition": 7.0, "cqrBgg": 6.1, "cqrCatalogBgg": 5.9, "cqrExecDelta": -0.99,
                      "cqr80": [5.8, 6.4], "cqr90": [5.5, 6.7], "probBgg750": 0.01,
                      "probBgg785": 0.0, "bggNorm100": 62.0, "lossAversion": 0.03 },
        "jointScore": 12.34, "jointScore5p": 56.78, "jointParetoStd": false
    });
    lablife_labd::rules::synth::enrich_record_with_cqr(&mut rec, Some(&model), false);
    let bgg_norm = rec["audience"]["bggNorm100"].as_f64().ok_or("bggNorm100")?;
    let (cat, exec, bgg) = (
        rec["audience"]["cqrCatalogBgg"].as_f64().ok_or("cat")?,
        rec["audience"]["cqrExecDelta"].as_f64().ok_or("exec")?,
        rec["audience"]["cqrBgg"].as_f64().ok_or("cqrBgg")?,
    );
    assert!(
        (cat - 5.9).abs() > 0.5 && (exec - -0.99).abs() > 0.2 && (cat + exec - bgg).abs() <= 0.002
    );
    assert_eq!(
        rec["jointScore"].as_f64(),
        Some(((0.55 * 80.0 + 0.45 * bgg_norm) * 100.0).round() / 100.0)
    );
    assert_eq!(
        rec["jointScore5p"].as_f64(),
        Some(((0.55 * 84.0 + 0.45 * bgg_norm) * 100.0).round() / 100.0)
    );
    Ok(())
}
