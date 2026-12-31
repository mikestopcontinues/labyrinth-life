use super::axes::{RulesLabSpec, count_rules_weight, make_spec};
use super::promotion::select_promoted_axes;
use super::{RulesLabAxes, RulesLabRow};
use anyhow::{Context, Result, anyhow, bail};
use std::collections::HashSet;
use std::path::Path;

const SANC_SCOPES: &[&str] = &[
    "self-or-perim",
    "self-and-perim",
    "card-only",
    "self-or-card",
    "self-and-card",
];

#[allow(clippy::too_many_arguments)]
fn make_v13_axes(
    board: &str,
    hm: &str,
    gs: &str,
    slot: &str,
    sm: &str,
    lk: &str,
    ph: &str,
    cmd: &str,
) -> RulesLabAxes {
    let mut ax = RulesLabAxes {
        board: board.into(),
        hazard_move: hm.into(),
        fresh_hex: "off".into(),
        goal_swap: gs.into(),
        sanctuary_slot: slot.into(),
        sanctuary_mode: if slot == "none" { "none" } else { sm }.into(),
        luck: if slot == "luck" { "sanctuary" } else { lk }.into(),
        philosophy_mode: if slot == "philosophy" {
            "sanctuary"
        } else {
            ph
        }
        .into(),
        command: cmd.into(),
        stealth_mode: "white-only".into(),
        charm_mode: "flip-only".into(),
        chapters_mode: "off".into(),
        side_hustle_mode: "off".into(),
        greed_reinvention: "on".into(),
        rules_weight: 0,
        target_offset: 0,
    };
    ax.rules_weight = count_rules_weight(&ax);
    ax
}

pub(super) fn build_wave_specs(
    wave: u8,
    _p_counts: &[usize],
    from_wave_path: Option<&Path>,
    top_power_pkgs_csv: Option<&str>,
) -> Result<Vec<RulesLabSpec>> {
    let mut specs: Vec<RulesLabSpec> = Vec::new();
    match wave {
        10 => {
            // Wave 1A: DefenseSlot x SanctuaryScope x Command factorial on Open table.
            for &slot in &["know-how", "luck", "philosophy"] {
                for &sm in SANC_SCOPES {
                    for &cmd in &["canon5", "canon3", "hijack3"] {
                        specs.push(make_spec(make_v13_axes(
                            "open",
                            "stop",
                            "draw2-pick1",
                            slot,
                            sm,
                            "draw3-keep3",
                            "discard-draw2-pick1",
                            cmd,
                        ))?);
                    }
                }
            }
            for &cmd in &["canon5", "canon3", "hijack3"] {
                specs.push(make_spec(make_v13_axes(
                    "open",
                    "stop",
                    "draw2-pick1",
                    "none",
                    "none",
                    "draw3-keep3",
                    "discard-draw2-pick1",
                    cmd,
                ))?);
            }
        }
        1 => {
            // Wave 1B: HazardMove x GoalSwap x top power packages on Open table.
            let pkgs = parse_or_default_pkgs(top_power_pkgs_csv)?;
            for &hm in &["stop", "ricochet"] {
                for &gs in &["blind-top", "draw2-pick1", "draw1-pick-hand"] {
                    for (slot, sm, lk, cmd) in &pkgs {
                        specs.push(make_spec(make_v13_axes(
                            "open",
                            hm,
                            gs,
                            slot,
                            sm,
                            lk,
                            "discard-draw2-pick1",
                            cmd,
                        ))?);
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
            let boards: &[&str] = if wave == 2 {
                &["open"]
            } else {
                &["open", "pm18"]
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
        other => bail!("Unsupported v13 rules-lab wave {other} (expected 10, 1, 2, 3, or 11)"),
    }
    Ok(specs)
}

fn parse_or_default_pkgs(
    top_power_pkgs_csv: Option<&str>,
) -> Result<Vec<(String, String, String, String)>> {
    if let Some(csv) = top_power_pkgs_csv {
        csv.split(',')
            .map(|entry| {
                let p: Vec<&str> = entry.split(':').collect();
                if p.len() != 4 {
                    bail!("expected slot:sm:luck:cmd in --power-pkgs, got `{entry}`");
                }
                Ok((p[0].into(), p[1].into(), p[2].into(), p[3].into()))
            })
            .collect()
    } else {
        Ok(vec![
            (
                "know-how".into(),
                "self-or-perim".into(),
                "draw3-keep3".into(),
                "hijack3".into(),
            ),
            (
                "know-how".into(),
                "card-only".into(),
                "draw3-keep3".into(),
                "hijack3".into(),
            ),
            (
                "luck".into(),
                "self-or-card".into(),
                "sanctuary".into(),
                "hijack3".into(),
            ),
            (
                "philosophy".into(),
                "self-and-card".into(),
                "draw2-keep3".into(),
                "canon3".into(),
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
