use super::axes::{V7Spec, count_rules_weight, make_spec};
use super::promotion::{is_coherent_void, select_promoted_axes};
use super::{V7Axes, V7LabRow};
use std::collections::HashSet;
use std::path::Path;

const SANC_STATES: &[(&str, &str)] = &[
    ("none", "none"),
    ("know-how", "perim-only"),
    ("know-how", "perim-inhab"),
    ("know-how", "self-and-perim"),
    ("deviance", "perim-only"),
    ("deviance", "perim-inhab"),
    ("deviance", "self-and-perim"),
];

pub(super) fn build_wave_specs(
    wave: u8,
    p_counts: &[usize],
    from_wave_path: Option<&Path>,
    top_power_pkgs_csv: Option<&str>,
) -> Vec<V7Spec> {
    let mut specs: Vec<V7Spec> = Vec::new();
    match wave {
        10 => {
            // Wave 1A: 100% exhaustive 3 TurnOrder × 3 Luck × 7 Sanctuary × 3 Command = 189 Open-Table power combos!
            for &to in &["move-first", "play-then-move", "choice"] {
                for &luck in &["replace-hand", "draw2-keep3", "draw3-keep3"] {
                    for &(slot, sm) in SANC_STATES {
                        for &cmd in &["canon5", "pos3", "hijack3"] {
                            let mut ax = V7Axes {
                                board: "open".into(),
                                turn_order: to.into(),
                                hazards: "canonical".into(),
                                void_rule: "auto-replace".into(),
                                hazard_move: "stop".into(),
                                luck: luck.into(),
                                sanctuary_slot: slot.into(),
                                sanctuary_mode: sm.into(),
                                command: cmd.into(),
                                rules_weight: 0,
                                know_how_override: String::new(),
                                deck_exhaustion: String::new(),
                                target_offset: 0,
                                ..Default::default()
                            };
                            ax.rules_weight = count_rules_weight(&ax);
                            specs.push(make_spec(ax));
                        }
                    }
                }
            }
        }
        1 => {
            // Wave 1B: 100% exhaustive 3 TurnOrder × 4 Hazards × 2 Void × 2 HazardMove × 3 Top Power Pkgs = 144 Open-Table configs!
            // Power packages can be overridden via `--power-pkgs "luck:slot:sm:cmd,..."` from Wave 1A winners!
            let pkgs: Vec<(String, String, String, String)> = if let Some(csv) = top_power_pkgs_csv
            {
                csv.split(',')
                    .map(|entry| {
                        let p: Vec<&str> = entry.split(':').collect();
                        assert_eq!(p.len(), 4, "expected luck:slot:sm:cmd in --power-pkgs");
                        (p[0].into(), p[1].into(), p[2].into(), p[3].into())
                    })
                    .collect()
            } else {
                vec![
                    (
                        "replace-hand".into(),
                        "none".into(),
                        "none".into(),
                        "canon5".into(),
                    ),
                    (
                        "draw2-keep3".into(),
                        "know-how".into(),
                        "perim-only".into(),
                        "pos3".into(),
                    ),
                    (
                        "draw2-keep3".into(),
                        "deviance".into(),
                        "perim-only".into(),
                        "pos3".into(),
                    ),
                ]
            };
            for &to in &["move-first", "play-then-move", "choice"] {
                for &hz in &["canonical", "all-three", "mismatch-only", "physical-only"] {
                    for &vd in &["auto-replace", "optional-swap"] {
                        for &hm in &["stop", "ricochet"] {
                            for (luck, slot, sm, cmd) in &pkgs {
                                let mut ax = V7Axes {
                                    board: "open".into(),
                                    turn_order: to.into(),
                                    hazards: hz.into(),
                                    void_rule: vd.into(),
                                    hazard_move: hm.into(),
                                    luck: luck.clone(),
                                    sanctuary_slot: slot.clone(),
                                    sanctuary_mode: sm.clone(),
                                    command: cmd.clone(),
                                    rules_weight: 0,
                                    know_how_override: String::new(),
                                    deck_exhaustion: String::new(),
                                    target_offset: 0,
                                    ..Default::default()
                                };
                                ax.rules_weight = count_rules_weight(&ax);
                                specs.push(make_spec(ax));
                            }
                        }
                    }
                }
            }
        }
        2 | 3 => {
            let src_path = from_wave_path.expect("Wave 2/3 requires --from-wave <json>");
            let raw = std::fs::read_to_string(src_path).expect("read --from-wave JSON");
            let prev_rows: Vec<V7LabRow> =
                serde_json::from_str(&raw).expect("parse prev wave JSON");
            let promoted = select_promoted_axes(&prev_rows, wave);
            let ch_cnt = promoted.iter().filter(|a| a.turn_order == "choice").count();
            let ptm_cnt = promoted
                .iter()
                .filter(|a| a.turn_order == "play-then-move")
                .count();
            let mf_cnt = promoted
                .iter()
                .filter(|a| a.turn_order == "move-first")
                .count();
            println!(
                "  Promoted {} Open-Table configs to Wave {wave} (choice={ch_cnt}, play-then-move={ptm_cnt}, move-first={mf_cnt})",
                promoted.len()
            );
            if wave == 3 {
                for (fi, ax) in promoted.iter().enumerate() {
                    println!(
                        "    Finalist #{}: {} | {} | {} | {} | {}:{}/{}:{}",
                        fi + 1,
                        ax.turn_order,
                        ax.hazards,
                        ax.void_rule,
                        ax.hazard_move,
                        ax.luck,
                        ax.sanctuary_slot,
                        ax.sanctuary_mode,
                        ax.command
                    );
                }
            }

            let boards: &[&str] = if wave == 2 {
                &["open"]
            } else {
                &["open", "pm9", "pm18"]
            };
            for base_ax in promoted {
                for &bd in boards {
                    let mut ax = base_ax.clone();
                    ax.board = bd.into();
                    specs.push(make_spec(ax));
                }
            }
        }
        11 => build_gap1_specs(&mut specs),
        12 => {
            // Gap 2: All 4 Active Hazard Corners on Standard Play
            let pkgs = default_top4_power_pkgs(top_power_pkgs_csv);
            for &to in &["move-first", "play-then-move", "choice"] {
                for &hz in &["physical-only", "canonical", "mismatch-only", "all-three"] {
                    for &vd in &["auto-replace", "optional-swap"] {
                        for &hm in &["stop", "ricochet"] {
                            for (luck, slot, sm, cmd) in &pkgs {
                                let mut ax = V7Axes {
                                    board: "open".into(),
                                    turn_order: to.into(),
                                    hazards: hz.into(),
                                    void_rule: vd.into(),
                                    hazard_move: hm.into(),
                                    luck: luck.clone(),
                                    sanctuary_slot: slot.clone(),
                                    sanctuary_mode: sm.clone(),
                                    command: cmd.clone(),
                                    rules_weight: 0,
                                    know_how_override: String::new(),
                                    deck_exhaustion: String::new(),
                                    target_offset: 0,
                                    ..Default::default()
                                };
                                ax.rules_weight = count_rules_weight(&ax);
                                specs.push(make_spec(ax));
                            }
                        }
                    }
                }
            }
        }
        13 => {
            // Gap 3: Expanded Play Mat (PM9 / PM18 / PM0) on the 28 remaining Wave 2 configs not in Wave 3!
            let src_path =
                from_wave_path.expect("Wave 13 requires --from-wave <v7-wave2-top36.json>");
            let raw = std::fs::read_to_string(src_path).expect("read Wave 2 JSON");
            let prev_rows: Vec<V7LabRow> = serde_json::from_str(&raw).expect("parse Wave 2 JSON");
            let w3_axes = select_promoted_axes(&prev_rows, 3);
            let w3_ids: HashSet<String> = w3_axes.into_iter().map(|ax| make_spec(ax).id).collect();
            let mut seen_open = HashSet::new();
            for r in &prev_rows {
                if r.axes.board == "open"
                    && !w3_ids.contains(&r.id)
                    && seen_open.insert(r.id.clone())
                {
                    for &bd in &["pm9", "pm18"] {
                        let mut ax = r.axes.clone();
                        ax.board = bd.into();
                        specs.push(make_spec(ax));
                    }
                }
            }
            println!(
                "  Gap 3 Play Mat expansion: {} remaining Wave 2 configs -> {} Play Mat specs",
                seen_open.len(),
                specs.len()
            );
        }
        14 => {
            // Gap 4: 100% Exact Power x Core Cross-Combos for Choice Per Turn (all 7 Sanctuary states = 63 power combos x 12 coherent cores)
            let existing_cells = load_existing_cells_from_csv(from_wave_path);
            let coherent_hz_vr: &[(&str, &str)] = &[
                ("canonical", "auto-replace"),
                ("mismatch-only", "auto-replace"),
                ("physical-only", "auto-replace"),
                ("physical-only", "optional-swap"),
                ("all-three", "auto-replace"),
                ("all-three", "optional-swap"),
            ];
            for &(hz, vr) in coherent_hz_vr {
                for &hm in &["stop", "ricochet"] {
                    for &luck in &["replace-hand", "draw2-keep3", "draw3-keep3"] {
                        for &(slot, sm) in SANC_STATES {
                            for &cmd in &["canon5", "pos3", "hijack3"] {
                                let mut ax = V7Axes {
                                    board: "open".into(),
                                    turn_order: "choice".into(),
                                    hazards: hz.into(),
                                    void_rule: vr.into(),
                                    hazard_move: hm.into(),
                                    luck: luck.into(),
                                    sanctuary_slot: slot.into(),
                                    sanctuary_mode: sm.into(),
                                    command: cmd.into(),
                                    rules_weight: 0,
                                    know_how_override: String::new(),
                                    deck_exhaustion: String::new(),
                                    target_offset: 0,
                                    ..Default::default()
                                };
                                ax.rules_weight = count_rules_weight(&ax);
                                let sp = make_spec(ax);
                                if p_counts.iter().any(|&p| {
                                    !existing_cells.contains(&(
                                        sp.id.clone(),
                                        p,
                                        sp.targets_by_p[p],
                                    ))
                                }) {
                                    specs.push(sp);
                                }
                            }
                        }
                    }
                }
            }
            println!(
                "  Gap 4 Choice Exact Powers: loaded {} existing (id,p,target) cells -> {} specs needing runs",
                existing_cells.len(),
                specs.len()
            );
        }
        15 => {
            // Gap 5: Remaining Full 3 TurnOrder x 4 Hazards x 2 Void x 2 Move x 63 Powers Matrix!
            // Sorted coherent-first so all 100% coherent 3-Turn-Order configs finish ~22h before the incoherent tail.
            let existing_cells = load_existing_cells_from_csv(from_wave_path);
            for &to in &["choice", "play-then-move", "move-first"] {
                for &hz in &["physical-only", "canonical", "mismatch-only", "all-three"] {
                    for &vr in &["auto-replace", "optional-swap"] {
                        for &hm in &["stop", "ricochet"] {
                            for &luck in &["replace-hand", "draw2-keep3", "draw3-keep3"] {
                                for &(slot, sm) in SANC_STATES {
                                    for &cmd in &["canon5", "pos3", "hijack3"] {
                                        let mut ax = V7Axes {
                                            board: "open".into(),
                                            turn_order: to.into(),
                                            hazards: hz.into(),
                                            void_rule: vr.into(),
                                            hazard_move: hm.into(),
                                            luck: luck.into(),
                                            sanctuary_slot: slot.into(),
                                            sanctuary_mode: sm.into(),
                                            command: cmd.into(),
                                            rules_weight: 0,
                                            know_how_override: String::new(),
                                            deck_exhaustion: String::new(),
                                            target_offset: 0,
                                            ..Default::default()
                                        };
                                        ax.rules_weight = count_rules_weight(&ax);
                                        let sp = make_spec(ax);
                                        if p_counts.iter().any(|&p| {
                                            !existing_cells.contains(&(
                                                sp.id.clone(),
                                                p,
                                                sp.targets_by_p[p],
                                            ))
                                        }) {
                                            specs.push(sp);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            specs.sort_by_key(|sp| !is_coherent_void(&sp.axes));
            let coherent_specs = specs.iter().filter(|sp| is_coherent_void(&sp.axes)).count();
            println!(
                "  Gap 5 Full Matrix: loaded {} existing (id,p,target) cells -> {} remaining specs ({} coherent first, {} incoherent tail)",
                existing_cells.len(),
                specs.len(),
                coherent_specs,
                specs.len() - coherent_specs
            );
        }
        other => panic!("Unsupported v7 wave {other} (expected 10, 1, 2, 3, or 11..=15)"),
    }
    specs
}

fn build_gap1_specs(specs: &mut Vec<V7Spec>) {
    // Gap 1: The 5 Newly Decoupled Standard-Play Engine Mechanics across our top Open-Table archetypes!
    let make_ax = |to: &str,
                   hz: &str,
                   vr: &str,
                   hm: &str,
                   lk: &str,
                   ss: &str,
                   sm: &str,
                   cmd: &str,
                   kho: &str,
                   de: &str,
                   toff: i16| {
        let mut ax = V7Axes {
            board: "open".into(),
            turn_order: to.into(),
            hazards: hz.into(),
            void_rule: vr.into(),
            hazard_move: hm.into(),
            luck: lk.into(),
            sanctuary_slot: ss.into(),
            sanctuary_mode: sm.into(),
            command: cmd.into(),
            rules_weight: 0,
            know_how_override: kho.into(),
            deck_exhaustion: de.into(),
            target_offset: toff,
            ..Default::default()
        };
        ax.rules_weight = count_rules_weight(&ax);
        ax
    };

    let mut seen = HashSet::new();
    let mut push_unique = |ax: V7Axes| {
        let sp = make_spec(ax);
        if seen.insert(sp.id.clone()) {
            specs.push(sp);
        }
    };

    // 4 core archetypes (Kit 2, Kit 1, Kit 3, Kit 4)
    let kit2 = (
        "choice",
        "physical-only",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
    );
    let kit1 = (
        "choice",
        "canonical",
        "auto-replace",
        "stop",
        "draw2-keep3",
        "deviance",
        "perim-inhab",
        "pos3",
    );
    let kit3 = (
        "choice",
        "mismatch-only",
        "auto-replace",
        "stop",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
    );
    let kit4 = (
        "move-first",
        "physical-only",
        "optional-swap",
        "stop",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
    );
    let arch4 = [kit2, kit1, kit3, kit4];
    let arch3 = [kit2, kit1, kit3];

    // 1A. Wall-Ricochet + Void-Stop (`ricochet-walls-stop-void`) across 6 spatial contexts
    for (to, hz, vr, _, lk, ss, sm, cmd) in arch4 {
        push_unique(make_ax(
            to,
            hz,
            vr,
            "ricochet-walls-stop-void",
            lk,
            ss,
            sm,
            cmd,
            "",
            "",
            0,
        ));
    }
    push_unique(make_ax(
        "choice",
        "physical-only",
        "auto-replace",
        "ricochet-walls-stop-void",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        0,
    ));
    push_unique(make_ax(
        "choice",
        "all-three",
        "optional-swap",
        "ricochet-walls-stop-void",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        0,
    ));

    // 1B. Decoupled Command across top 3 Choice archetypes
    for (to, hz, vr, hm, lk, ss, sm, _) in arch3 {
        for cmd in ["canon5", "canon3", "pos5", "pos3", "hijack3"] {
            push_unique(make_ax(to, hz, vr, hm, lk, ss, sm, cmd, "", "", 0));
        }
    }

    // 1C. 1-Edit Deviance->Sanctuary + Printed Know-How (RemoveOnly) across 3 scopes x 4 archetypes
    for (to, hz, vr, hm, lk, _, _, cmd) in arch4 {
        for sm in ["self-and-perim", "perim-inhab", "perim-only"] {
            push_unique(make_ax(
                to,
                hz,
                vr,
                hm,
                lk,
                "deviance",
                sm,
                cmd,
                "remove-only",
                "",
                0,
            ));
        }
    }

    // 1D. Target Point Ladder (T-2 and T+2; plus T+1/+2 on Choice Physical-Only to test 2P T=19/20!)
    for (to, hz, vr, hm, lk, ss, sm, cmd) in arch4 {
        push_unique(make_ax(to, hz, vr, hm, lk, ss, sm, cmd, "", "", -2));
        push_unique(make_ax(to, hz, vr, hm, lk, ss, sm, cmd, "", "", 2));
    }
    push_unique(make_ax(
        "choice",
        "physical-only",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        1,
    ));
    push_unique(make_ax(
        "choice",
        "all-three",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        -2,
    ));
    push_unique(make_ax(
        "choice",
        "all-three",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "",
        2,
    ));

    // 1E. No-Reshuffle Deck Exhaustion (SuddenDeathOnly) across 8 contexts
    for (to, hz, vr, hm, lk, ss, sm, cmd) in arch4 {
        push_unique(make_ax(
            to,
            hz,
            vr,
            hm,
            lk,
            ss,
            sm,
            cmd,
            "",
            "no-reshuffle-sd",
            0,
        ));
    }
    push_unique(make_ax(
        "choice",
        "physical-only",
        "auto-replace",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "no-reshuffle-sd",
        0,
    ));
    push_unique(make_ax(
        "choice",
        "all-three",
        "optional-swap",
        "ricochet",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "no-reshuffle-sd",
        0,
    ));
    push_unique(make_ax(
        "play-then-move",
        "physical-only",
        "optional-swap",
        "stop",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "no-reshuffle-sd",
        0,
    ));
    push_unique(make_ax(
        "move-first",
        "canonical",
        "auto-replace",
        "stop",
        "replace-hand",
        "know-how",
        "self-and-perim",
        "hijack3",
        "",
        "no-reshuffle-sd",
        0,
    ));

    // 1F. High-value cross-interactions
    for (to, hz, vr, _, lk, ss, sm, _) in [kit2, kit1] {
        for cmd in ["canon3", "pos5", "hijack3"] {
            push_unique(make_ax(
                to,
                hz,
                vr,
                "ricochet-walls-stop-void",
                lk,
                ss,
                sm,
                cmd,
                "",
                "",
                0,
            ));
        }
    }
    for (to, hz, vr, hm, lk, ss, sm, cmd) in arch3 {
        push_unique(make_ax(
            to,
            hz,
            vr,
            hm,
            lk,
            ss,
            sm,
            cmd,
            "",
            "no-reshuffle-sd",
            -2,
        ));
    }
}

fn default_top4_power_pkgs(
    top_power_pkgs_csv: Option<&str>,
) -> Vec<(String, String, String, String)> {
    if let Some(csv) = top_power_pkgs_csv {
        csv.split(',')
            .map(|entry| {
                let p: Vec<&str> = entry.split(':').collect();
                assert_eq!(p.len(), 4, "expected luck:slot:sm:cmd in --power-pkgs");
                (p[0].into(), p[1].into(), p[2].into(), p[3].into())
            })
            .collect()
    } else {
        vec![
            (
                "replace-hand".into(),
                "know-how".into(),
                "self-and-perim".into(),
                "pos5".into(),
            ),
            (
                "draw2-keep3".into(),
                "deviance".into(),
                "self-and-perim".into(),
                "hijack3".into(),
            ),
            (
                "draw2-keep3".into(),
                "deviance".into(),
                "perim-inhab".into(),
                "pos3".into(),
            ),
            (
                "draw2-keep3".into(),
                "know-how".into(),
                "perim-inhab".into(),
                "canon5".into(),
            ),
        ]
    }
}

/// Loads already-simulated `(id, players, target)` cells from one or more comma-separated JSON wave paths.
pub(super) fn load_existing_cells_from_csv(
    from_wave_path: Option<&Path>,
) -> HashSet<(String, usize, i16)> {
    let mut cells = HashSet::new();
    let Some(path) = from_wave_path else {
        return cells;
    };
    let s = path.to_string_lossy();
    for part in s.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let raw = std::fs::read_to_string(trimmed)
            .unwrap_or_else(|e| panic!("read existing wave JSON {trimmed}: {e}"));
        let rows: Vec<V7LabRow> = serde_json::from_str(&raw)
            .unwrap_or_else(|e| panic!("parse existing wave JSON {trimmed}: {e}"));
        for r in rows {
            cells.insert((r.id, r.players, r.target));
        }
    }
    cells
}
