use super::axes::{RulesLabSpec, count_rules_weight, make_spec};
use super::promotion::{is_coherent_void, select_promoted_axes};
use super::{RulesLabAxes, RulesLabRow};
use anyhow::{Context, Result, anyhow, bail};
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
) -> Result<Vec<RulesLabSpec>> {
    let mut specs: Vec<RulesLabSpec> = Vec::new();
    match wave {
        10 => {
            // Wave 1A: 100% exhaustive 3 TurnOrder × 3 Luck × 7 Sanctuary × 3 Command = 189 Open-Table power combos!
            for &to in &["move-first", "play-then-move", "choice"] {
                for &luck in &["replace-hand", "draw2-keep3", "draw3-keep3"] {
                    for &(slot, sm) in SANC_STATES {
                        for &cmd in &["canon5", "pos3", "hijack3"] {
                            let mut ax = RulesLabAxes {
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
                            specs.push(make_spec(ax)?);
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
                parse_power_pkgs_csv(csv)?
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
                                let mut ax = RulesLabAxes {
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
                                specs.push(make_spec(ax)?);
                            }
                        }
                    }
                }
            }
        }
        2 | 3 => {
            let src_path =
                from_wave_path.ok_or_else(|| anyhow!("Wave {wave} requires --from-wave <json>"))?;
            let raw = std::fs::read_to_string(src_path)
                .with_context(|| format!("read --from-wave JSON {}", src_path.display()))?;
            let prev_rows: Vec<RulesLabRow> = serde_json::from_str(&raw)
                .with_context(|| format!("parse prev wave JSON {}", src_path.display()))?;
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
                    specs.push(make_spec(ax)?);
                }
            }
        }
        11 => super::wave_specs_mechanics::build_mechanics_specs(&mut specs)?,
        12 => {
            // Gap 2: All 4 Active Hazard Corners on Standard Play
            let pkgs = default_top4_power_pkgs(top_power_pkgs_csv)?;
            for &to in &["move-first", "play-then-move", "choice"] {
                for &hz in &["physical-only", "canonical", "mismatch-only", "all-three"] {
                    for &vd in &["auto-replace", "optional-swap"] {
                        for &hm in &["stop", "ricochet"] {
                            for (luck, slot, sm, cmd) in &pkgs {
                                let mut ax = RulesLabAxes {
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
                                specs.push(make_spec(ax)?);
                            }
                        }
                    }
                }
            }
        }
        13 => {
            // Gap 3: Expanded Play Mat (PM9 / PM18 / PM0) on the 28 remaining Wave 2 configs not in Wave 3!
            let src_path = from_wave_path
                .ok_or_else(|| anyhow!("Wave 13 requires --from-wave <wave2-top36.json>"))?;
            let raw = std::fs::read_to_string(src_path)
                .with_context(|| format!("read Wave 2 JSON {}", src_path.display()))?;
            let prev_rows: Vec<RulesLabRow> = serde_json::from_str(&raw)
                .with_context(|| format!("parse Wave 2 JSON {}", src_path.display()))?;
            let w3_axes = select_promoted_axes(&prev_rows, 3);
            let mut w3_ids = HashSet::with_capacity(w3_axes.len());
            for ax in w3_axes {
                w3_ids.insert(make_spec(ax)?.id);
            }
            let mut seen_open = HashSet::new();
            for r in &prev_rows {
                if r.axes.board == "open"
                    && !w3_ids.contains(&r.id)
                    && seen_open.insert(r.id.clone())
                {
                    for &bd in &["pm9", "pm18"] {
                        let mut ax = r.axes.clone();
                        ax.board = bd.into();
                        specs.push(make_spec(ax)?);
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
            let existing_cells = load_existing_cells_from_csv(from_wave_path)?;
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
                                let mut ax = RulesLabAxes {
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
                                let sp = make_spec(ax)?;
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
            let existing_cells = load_existing_cells_from_csv(from_wave_path)?;
            for &to in &["choice", "play-then-move", "move-first"] {
                for &hz in &["physical-only", "canonical", "mismatch-only", "all-three"] {
                    for &vr in &["auto-replace", "optional-swap"] {
                        for &hm in &["stop", "ricochet"] {
                            for &luck in &["replace-hand", "draw2-keep3", "draw3-keep3"] {
                                for &(slot, sm) in SANC_STATES {
                                    for &cmd in &["canon5", "pos3", "hijack3"] {
                                        let mut ax = RulesLabAxes {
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
                                        let sp = make_spec(ax)?;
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
        other => bail!("Unsupported rules-lab wave {other} (expected 10, 1, 2, 3, or 11..=15)"),
    }
    Ok(specs)
}

fn parse_power_pkgs_csv(csv: &str) -> Result<Vec<(String, String, String, String)>> {
    csv.split(',')
        .map(|entry| {
            let p: Vec<&str> = entry.split(':').collect();
            if p.len() != 4 {
                bail!("expected luck:slot:sm:cmd in --power-pkgs, got `{entry}`");
            }
            Ok((p[0].into(), p[1].into(), p[2].into(), p[3].into()))
        })
        .collect()
}

fn default_top4_power_pkgs(
    top_power_pkgs_csv: Option<&str>,
) -> Result<Vec<(String, String, String, String)>> {
    if let Some(csv) = top_power_pkgs_csv {
        parse_power_pkgs_csv(csv)
    } else {
        Ok(vec![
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
        ])
    }
}

/// Loads already-simulated `(id, players, target)` cells from one or more comma-separated JSON wave paths.
pub(super) fn load_existing_cells_from_csv(
    from_wave_path: Option<&Path>,
) -> Result<HashSet<(String, usize, i16)>> {
    let mut cells = HashSet::new();
    let Some(path) = from_wave_path else {
        return Ok(cells);
    };
    let s = path.to_string_lossy();
    for part in s.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let raw = std::fs::read_to_string(trimmed)
            .with_context(|| format!("read existing wave JSON {trimmed}"))?;
        let rows: Vec<RulesLabRow> = serde_json::from_str(&raw)
            .with_context(|| format!("parse existing wave JSON {trimmed}"))?;
        for r in rows {
            cells.insert((r.id, r.players, r.target));
        }
    }
    Ok(cells)
}
