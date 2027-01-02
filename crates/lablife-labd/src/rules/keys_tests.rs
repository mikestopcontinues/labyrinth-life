//! Unit tests for active-sweep matching and dual-frontier (global historical + active sweep)
//! client summary stratification inside `MAX_CLIENT_SUMMARY_RECORDS`.

use super::*;
use crate::rules::model::{AiSummaryWire, AudienceSummaryWire, BayesSummaryWire};
use lablife_audience::RulesetAxes;
use serde_json::json;

fn mk_rec(
    key: &str,
    board: &str,
    command: &str,
    slot: &str,
    luck: &str,
    scores: (f64, f64, f64),
) -> JointSummaryRecord {
    let (eb5, cqr_bgg, joint) = scores;
    JointSummaryRecord {
        key: key.to_owned(),
        id: key.to_owned(),
        label: key.to_owned(),
        tags: Vec::new(),
        axes: RulesetAxes {
            board: board.to_owned(),
            hazard_move: "stop".to_owned(),
            fresh_hex: "off".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            sanctuary_slot: slot.to_owned(),
            sanctuary_mode: "self-or-perim".to_owned(),
            luck: luck.to_owned(),
            philosophy_mode: "discard-blind-top".to_owned(),
            command: command.to_owned(),
            stealth_mode: "white-only".to_owned(),
            charm_mode: "flip-only".to_owned(),
            chapters_mode: "off".to_owned(),
            side_hustle_mode: "off".to_owned(),
            greed_reinvention: "on".to_owned(),
            rules_weight: 2,
            target_offset: 0,
        },
        coherent: true,
        ok_all: true,
        ai: AiSummaryWire {
            eb5: Some(eb5),
            avg_n: Some(36.0),
            ..AiSummaryWire::default()
        },
        cell_count: 4,
        cells: Vec::new(),
        audience: AudienceSummaryWire {
            cqr_bgg: Some(cqr_bgg),
            ..AudienceSummaryWire::default()
        },
        joint_score: joint,
        joint_score_5p: joint,
        joint_pareto_std: false,
        bayes: Some(BayesSummaryWire {
            source: Some("measured".to_owned()),
            ..BayesSummaryWire::default()
        }),
        extra: serde_json::Map::new(),
    }
}

#[test]
fn matches_active_sweep_respects_conditional_sanctuary_and_optional_defaults() {
    let sweep = json!({
        "axes": {
            "board": ["open"],
            "hazard_move": ["stop"],
            "sanctuary_slot": ["luck"],
            "sanctuary_mode": ["self-or-perim"],
            "luck": ["replace-hand"],
            "command": ["hijack3"]
        }
    });

    // `sanctuary_slot == "luck"` makes `luck` inactive, so `draw3-keep3` still matches.
    let active_rec = mk_rec(
        "act",
        "open",
        "hijack3",
        "luck",
        "draw3-keep3",
        (82.0, 7.6, 82.0),
    );
    assert!(matches_active_sweep_config(&active_rec, Some(&sweep)));

    // Different `command` fails.
    let wrong_cmd = mk_rec(
        "bad-cmd",
        "open",
        "canon5",
        "luck",
        "draw3-keep3",
        (82.0, 7.6, 82.0),
    );
    assert!(!matches_active_sweep_config(&wrong_cmd, Some(&sweep)));

    // Non-default optional axis value (`chapters_mode = "midlife-50"`) fails when omitted in sweep.
    let mut wrong_opt = active_rec.clone();
    wrong_opt.axes.chapters_mode = "midlife-50".to_owned();
    assert!(!matches_active_sweep_config(&wrong_opt, Some(&sweep)));

    // Absent sweep returns false.
    assert!(!matches_active_sweep_config(&active_rec, None));
}

#[test]
fn stratification_preserves_both_historical_and_active_leaders_within_cap() {
    let sweep = json!({
        "axes": {
            "board": ["pm18"],
            "hazard_move": ["stop"],
            "sanctuary_slot": ["know-how"],
            "sanctuary_mode": ["self-or-perim"],
            "luck": ["draw3-keep3"],
            "command": ["hijack3"]
        }
    });

    let mut records = Vec::new();
    // 60 high-scoring historical records (`board = open`) that would normally crowd out lower-ranked active records.
    for i in 0..60 {
        let mut r = mk_rec(
            &format!("hist-{i}"),
            "open",
            "canon5",
            "know-how",
            "draw3-keep3",
            (85.0 + (i as f64) * 0.05, 7.70, 90.0 + (i as f64) * 0.05),
        );
        r.joint_pareto_std = i == 59;
        records.push(r);
    }
    // 30 lower-scoring active-sweep records (`board = pm18`, `command = hijack3`).
    for i in 0..30 {
        records.push(mk_rec(
            &format!("act-{i}"),
            "pm18",
            "hijack3",
            "know-how",
            "draw3-keep3",
            (78.0 + (i as f64) * 0.05, 7.50, 78.0 + (i as f64) * 0.05),
        ));
    }

    let mut pinned = HashSet::new();
    pinned.insert("hist-59".to_owned());
    pinned.insert("act-29".to_owned());

    let selected = select_ui_summary_records_with_sweep_typed(
        &records,
        &pinned,
        Some("hist-59"),
        Some(&sweep),
        20,
    );
    assert_eq!(selected.len(), 20);
    let keys: HashSet<&str> = selected.iter().map(|r| r.key.as_str()).collect();
    assert!(
        keys.contains("hist-59"),
        "historical global leader must be kept"
    );
    assert!(keys.contains("act-29"), "active sweep leader must be kept");
    let active_count = keys.iter().filter(|k| k.starts_with("act-")).count();
    let hist_count = keys.iter().filter(|k| k.starts_with("hist-")).count();
    assert!(
        active_count >= 5,
        "expected active-sweep quota, got {active_count}"
    );
    assert!(
        hist_count >= 5,
        "expected historical quota, got {hist_count}"
    );
}

#[test]
fn active_backfill_retains_rows_below_global_cap_and_overview_ranks_globally() {
    use crate::rules::build::parse_and_rank_rules_rows;
    use lablife_store::mp::{MpAxisScoreRow, SqliteConfigSummaryRow};

    let sweep = json!({
        "axes": {
            "board": ["pm18"],
            "hazard_move": ["stop"],
            "sanctuary_slot": ["know-how"],
            "sanctuary_mode": [],
            "luck": [],
            "command": ["hijack3"]
        }
    });

    let mk_axis_row =
        |board: &str, cmd: &str, smode: &str, luck: &str, score: f64| MpAxisScoreRow {
            board: board.to_owned(),
            hazard_move: "stop".to_owned(),
            fresh_hex: "off".to_owned(),
            goal_swap: "draw2-pick1".to_owned(),
            sanctuary_slot: "know-how".to_owned(),
            sanctuary_mode: smode.to_owned(),
            luck: luck.to_owned(),
            philosophy_mode: "discard-blind-top".to_owned(),
            command: cmd.to_owned(),
            stealth_mode: "white-only".to_owned(),
            charm_mode: "flip-only".to_owned(),
            chapters_mode: "off".to_owned(),
            side_hustle_mode: "off".to_owned(),
            greed_reinvention: "on".to_owned(),
            avg_n: 36,
            joint_score_5p: score,
        };

    // Empty `sanctuary_mode`/`luck` in sweep align with `AxisId::rules_default()` (L4).
    let active_axis = mk_axis_row("pm18", "hijack3", "self-or-perim", "draw3-keep3", 70.0);
    let non_default_axis = mk_axis_row("pm18", "hijack3", "card-only", "draw3-keep3", 99.0);
    let picked =
        select_top_active_keys_per_board(&[active_axis, non_default_axis], Some(&sweep), 5);
    assert_eq!(picked.len(), 1);
    let active_key = picked[0].clone();

    let to_summary = |key: &str, board: &str, cmd: &str, score: f64| -> SqliteConfigSummaryRow {
        SqliteConfigSummaryRow {
            key: key.to_owned(),
            id: key.to_owned(),
            label: key.to_owned(),
            coherent: true,
            ok_all: true,
            joint_pareto_std: false,
            joint_score: score,
            joint_score_5p: score,
            tags_json: "[]".to_owned(),
            axes_json: serde_json::to_string(&json!({
                "board": board, "hazard_move": "stop", "fresh_hex": "off",
                "goal_swap": "draw2-pick1", "sanctuary_slot": "know-how",
                "sanctuary_mode": "self-or-perim", "luck": "draw3-keep3",
                "philosophy_mode": "discard-blind-top", "command": cmd,
                "stealth_mode": "white-only", "charm_mode": "flip-only",
                "chapters_mode": "off", "side_hustle_mode": "off", "greed_reinvention": "on",
                "rules_weight": 2
            }))
            .unwrap_or_default(),
            ai_json: serde_json::to_string(&json!({"eb5": score, "avgN": 36.0}))
                .unwrap_or_default(),
            audience_summary_json: serde_json::to_string(&json!({"cqrBgg": 7.5 + score * 0.001}))
                .unwrap_or_default(),
            bayes_json: Some(r#"{"source":"measured"}"#.to_owned()),
        }
    };

    // 10 higher-scoring historical rows exceed `max_ui_summary_records = 6`, yet `active_rows`
    // chained ahead ensures the low-scoring active row survives and is pinned (H2).
    let measured_rows: Vec<SqliteConfigSummaryRow> = (0..10)
        .map(|i| to_summary(&format!("hist-{i}"), "open", "canon5", 90.0 + (i as f64)))
        .collect();
    let active_rows = vec![to_summary(&active_key, "pm18", "hijack3", 70.0)];

    let pool = parse_and_rank_rules_rows(
        &[],
        &active_rows,
        &measured_rows,
        &[],
        None,
        false,
        None,
        Some(&sweep),
        6,
        6,
    );
    assert!(pool.records.iter().any(|r| r.key == active_key));
    assert!(pool.pinned.contains(&active_key));

    // Overview candidate slice ranks globally (priority, pinned, then global joint_score_5p) (M2).
    let mut ui = vec![
        mk_rec(
            "low-active",
            "pm18",
            "hijack3",
            "know-how",
            "draw3-keep3",
            (70.0, 7.4, 70.0),
        ),
        mk_rec(
            "mid-hist",
            "open",
            "canon5",
            "know-how",
            "draw3-keep3",
            (88.0, 7.6, 88.0),
        ),
        mk_rec(
            "top-hist",
            "open",
            "canon5",
            "know-how",
            "draw3-keep3",
            (95.0, 7.8, 95.0),
        ),
    ];
    ui[1].joint_pareto_std = true;
    let empty_pinned = HashSet::new();
    let ov = select_overview_candidates(&ui, Some("top-hist"), &empty_pinned, 2);
    assert_eq!(
        ov.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(),
        vec!["top-hist", "mid-hist"]
    );
}
