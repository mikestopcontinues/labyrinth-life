//! Analytical print-scale `Card_N` Role Hexagon text clearance & auto-line-wrap solver
//! built directly on `lablife_core::card_geometry::build_static_card_geometry().print`
//! (`90,090 / 84,084` exact print coordinates, zero native C/sharp dependencies).
//!
//! Strictly separates:
//! - **Hard physical border clipping** (`min_clearance_mm < 0.0`) — text crosses the hex border.
//! - **Tight safe-margin advisories** (`0.0 <= min_clearance_mm < safe_margin_mm`) — inside
//!   the border, flagged for human 1:1 proof inspection rather than blind font shrinking.

use crate::error::{JuryError, JuryResult};
use lablife_core::build_static_card_geometry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

const MM_PER_PRINT_UNIT: f64 = 88.9 / 180_180.0;
/// Recommended print safe margin inside the `Card_N` Role Hexagon inner border (mm).
pub const DEFAULT_SAFE_MARGIN_MM: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClearanceStatus {
    /// Text physically touches or crosses the inner hex border (`min_clearance_mm < 0.0`).
    HardClip,
    /// Inside border, but tighter than the recommended print safe margin (`0.0 <= mm < safe_margin_mm`).
    TightMarginAdvisory,
    /// Meets or exceeds the recommended print safe margin (`mm >= safe_margin_mm`).
    Comfortable,
}

/// Classifies a measured print clearance (mm) into hard clip vs. safe-margin advisory vs. comfortable.
#[must_use]
pub fn classify_clearance(min_clearance_mm: f64, safe_margin_mm: f64) -> ClearanceStatus {
    if min_clearance_mm < 0.0 {
        ClearanceStatus::HardClip
    } else if min_clearance_mm < safe_margin_mm {
        ClearanceStatus::TightMarginAdvisory
    } else {
        ClearanceStatus::Comfortable
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormattedCustomRoleText {
    pub flat_name: String,
    pub print_name: String,
    pub min_clearance_mm: f64,
    pub safe_margin_mm: f64,
    pub clearance_status: ClearanceStatus,
    pub line_count: usize,
    pub preserved_explicit_line_breaks: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleClearanceAuditRow {
    pub id: String,
    pub print_name: String,
    pub line_count: usize,
    pub min_clearance_mm: f64,
    pub clearance_status: ClearanceStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckClearanceAuditReport {
    pub safe_margin_mm: f64,
    pub total_roles: usize,
    pub hard_clip_count: usize,
    pub tight_margin_advisory_count: usize,
    pub comfortable_count: usize,
    pub worst_clearance_mm: f64,
    pub hard_clips: Vec<RoleClearanceAuditRow>,
    pub tight_margin_advisories: Vec<RoleClearanceAuditRow>,
}

/// Estimates Avenir-family advance width in font-size units for a single character.
fn char_width_em(ch: char) -> f64 {
    match ch {
        ' ' => 0.28,
        'i' | 'l' | 'I' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' => 0.26,
        'f' | 'j' | 'r' | 't' | '-' | '(' | ')' => 0.36,
        'm' | 'w' | 'M' | 'W' => 0.86,
        'A'..='Z' => 0.68,
        '0'..='9' => 0.56,
        _ => 0.54,
    }
}

fn line_width_print_units(line: &str, font_size: f64) -> f64 {
    line.chars().map(char_width_em).sum::<f64>() * font_size
}

const SQRT3: f64 = 1.732_050_807_568_877_2;
const HALF_SQRT3: f64 = SQRT3 * 0.5;

/// Exact horizontal half-width inside a pointy-top regular hexagon of circumradius `R`
/// at vertical offset `y` (matching `lablife_core::card_geometry` where `role_hex_path` is
/// built with `pointy_top = true`, shrunk inward by `half_stroke` along all 6 edge normals).
#[must_use]
pub fn pointy_top_hex_half_width_at_y(y: f64, hex_circumradius: f64, half_stroke: f64) -> f64 {
    let a_prime = hex_circumradius * HALF_SQRT3 - half_stroke;
    if a_prime <= 0.0 {
        return 0.0;
    }
    let r_prime = a_prime / HALF_SQRT3;
    let abs_y = y.abs();
    if abs_y <= r_prime * 0.5 {
        a_prime
    } else if abs_y < r_prime {
        (r_prime - abs_y) * SQRT3
    } else {
        0.0
    }
}

fn pointy_top_signed_normal_margin(half_w: f64, y: f64, a_prime: f64) -> f64 {
    let abs_x = half_w.abs();
    let abs_y = y.abs();
    let vertical_margin = a_prime - abs_x;
    let slanted_margin = a_prime - (0.5 * abs_x + HALF_SQRT3 * abs_y);
    vertical_margin.min(slanted_margin)
}

/// Measures the exact minimum margin in millimeters between a multi-line role title and the
/// inner boundary of the pointy-top `Card_N` Role Hexagon at canonical print scale (`90,090 / 84,084`).
#[must_use]
pub fn measure_multiline_role_clearance_mm(print_text: &str) -> f64 {
    let geom = build_static_card_geometry();
    let metrics = &geom.print;
    let lines: Vec<&str> = print_text
        .split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if lines.is_empty() {
        return 0.0;
    }

    let hex_r = metrics.role_hex_radius;
    let half_stroke = metrics.role_hex_border_width * 0.5;
    let a_prime = hex_r * HALF_SQRT3 - half_stroke;
    let cap_height = metrics.role_font_size * 0.72;
    let descender = metrics.role_font_size * 0.22;

    let mut min_clearance_units = f64::INFINITY;
    let n = lines.len() as f64;
    for (idx, line) in lines.iter().enumerate() {
        let baseline_y =
            (idx as f64 - (n - 1.0) * 0.5) * metrics.role_line_height + metrics.role_baseline_shift;
        let top_y = baseline_y - cap_height;
        let bot_y = baseline_y + descender;
        let half_w = line_width_print_units(line, metrics.role_font_size) * 0.5;

        for corner_y in [top_y, bot_y] {
            let margin = pointy_top_signed_normal_margin(half_w, corner_y, a_prime);
            min_clearance_units = min_clearance_units.min(margin);
        }
    }

    let mm = min_clearance_units * MM_PER_PRINT_UNIT;
    (mm * 100.0).round() / 100.0
}

/// Audits a collection of `(id, print_name)` roles, separating hard border clips (`< 0.0 mm`)
/// from tight safe-margin advisories (`0.0 <= mm < safe_margin_mm`).
#[must_use]
pub fn audit_roles_clearance(
    roles: &[(String, String)],
    safe_margin_mm: f64,
) -> DeckClearanceAuditReport {
    let mut hard_clips = Vec::new();
    let mut tight_margin_advisories = Vec::new();
    let mut comfortable_count = 0usize;
    let mut worst_clearance_mm = f64::INFINITY;

    for (id, raw_name) in roles {
        let normalized = raw_name.replace("\\n", "\n");
        let lines: Vec<&str> = normalized
            .split('\n')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let print_name = lines.join("\n");
        let mm = measure_multiline_role_clearance_mm(&print_name);
        worst_clearance_mm = worst_clearance_mm.min(mm);
        let status = classify_clearance(mm, safe_margin_mm);
        let row = RoleClearanceAuditRow {
            id: id.clone(),
            print_name,
            line_count: lines.len(),
            min_clearance_mm: mm,
            clearance_status: status,
        };
        match status {
            ClearanceStatus::HardClip => hard_clips.push(row),
            ClearanceStatus::TightMarginAdvisory => tight_margin_advisories.push(row),
            ClearanceStatus::Comfortable => comfortable_count += 1,
        }
    }

    hard_clips.sort_by(|a, b| a.min_clearance_mm.total_cmp(&b.min_clearance_mm));
    tight_margin_advisories.sort_by(|a, b| a.min_clearance_mm.total_cmp(&b.min_clearance_mm));

    DeckClearanceAuditReport {
        safe_margin_mm,
        total_roles: roles.len(),
        hard_clip_count: hard_clips.len(),
        tight_margin_advisory_count: tight_margin_advisories.len(),
        comfortable_count,
        worst_clearance_mm: if worst_clearance_mm.is_finite() {
            worst_clearance_mm
        } else {
            0.0
        },
        hard_clips,
        tight_margin_advisories,
    }
}

#[derive(Debug, Deserialize)]
struct BaseRolesFile {
    roles: Vec<BaseRoleEntry>,
}

#[derive(Debug, Deserialize)]
struct BaseRoleEntry {
    id: String,
    name: String,
}

/// Reads a `data/roles/base.json`-formatted file and audits Role Hexagon clearance across all entries.
pub fn audit_roles_json_file(
    path: &Path,
    safe_margin_mm: f64,
) -> JuryResult<DeckClearanceAuditReport> {
    if !safe_margin_mm.is_finite() || safe_margin_mm < 0.0 {
        return Err(JuryError::InvalidInput(format!(
            "safe_margin_mm must be finite and non-negative, got {safe_margin_mm}"
        )));
    }
    let raw = std::fs::read_to_string(path).map_err(|source| JuryError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let parsed: BaseRolesFile = serde_json::from_str(&raw)?;
    let pairs: Vec<(String, String)> = parsed.roles.into_iter().map(|r| (r.id, r.name)).collect();
    Ok(audit_roles_clearance(&pairs, safe_margin_mm))
}

fn join_hyphenated_tokens(slice: &[String]) -> String {
    slice.join(" ").replace("- ", "-")
}

fn collect_line_wraps(
    tokens: &[String],
    start: usize,
    acc: &mut Vec<String>,
    target_lines: usize,
    max_line_chars: usize,
    out: &mut BTreeSet<String>,
) {
    if acc.len() + 1 == target_lines {
        let last = join_hyphenated_tokens(&tokens[start..]);
        if last.chars().count() <= max_line_chars {
            let mut full = acc.clone();
            full.push(last);
            out.insert(full.join("\n"));
        }
        return;
    }
    let remaining_lines = target_lines - 1 - acc.len();
    let max_end = tokens.len().saturating_sub(remaining_lines);
    for end in (start + 1)..=max_end {
        let line = join_hyphenated_tokens(&tokens[start..end]);
        if line.chars().count() > max_line_chars {
            break;
        }
        acc.push(line);
        collect_line_wraps(tokens, end, acc, target_lines, max_line_chars, out);
        acc.pop();
    }
}

/// Normalizes custom role input, preserving explicit `\n` line breaks or selecting the optimal
/// balanced multi-line wrap maximizing Role Hexagon print clearance in mm.
pub fn resolve_custom_role_formatting(raw_input: &str) -> JuryResult<FormattedCustomRoleText> {
    let normalized = raw_input.replace("\\n", "\n");
    let explicit_lines: Vec<String> = normalized
        .split('\n')
        .map(|l| {
            l.trim()
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|l| !l.is_empty())
        .collect();
    if explicit_lines.is_empty() {
        return Err(JuryError::InvalidInput(
            "custom role text cannot be empty".to_owned(),
        ));
    }

    let flat_name = explicit_lines
        .join(" ")
        .replace("- ", "-")
        .trim()
        .to_owned();
    if explicit_lines.len() > 1 {
        let print_name = explicit_lines.join("\n");
        let min_clearance_mm = measure_multiline_role_clearance_mm(&print_name);
        return Ok(FormattedCustomRoleText {
            flat_name,
            print_name,
            min_clearance_mm,
            safe_margin_mm: DEFAULT_SAFE_MARGIN_MM,
            clearance_status: classify_clearance(min_clearance_mm, DEFAULT_SAFE_MARGIN_MM),
            line_count: explicit_lines.len(),
            preserved_explicit_line_breaks: true,
        });
    }

    let mut tokens: Vec<String> = Vec::new();
    for raw_tok in flat_name.split_whitespace() {
        if raw_tok.contains('-') && raw_tok.chars().count() >= 9 {
            let parts: Vec<&str> = raw_tok.split('-').collect();
            for (idx, part) in parts.iter().enumerate() {
                if idx + 1 < parts.len() {
                    tokens.push(format!("{part}-"));
                } else {
                    tokens.push((*part).to_owned());
                }
            }
        } else {
            tokens.push(raw_tok.to_owned());
        }
    }

    if tokens.len() <= 1 {
        let min_clearance_mm = measure_multiline_role_clearance_mm(&flat_name);
        return Ok(FormattedCustomRoleText {
            flat_name: flat_name.clone(),
            print_name: flat_name,
            min_clearance_mm,
            safe_margin_mm: DEFAULT_SAFE_MARGIN_MM,
            clearance_status: classify_clearance(min_clearance_mm, DEFAULT_SAFE_MARGIN_MM),
            line_count: 1,
            preserved_explicit_line_breaks: false,
        });
    }

    let mut cands = BTreeSet::new();
    if flat_name.chars().count() <= 16 {
        cands.insert(flat_name.clone());
    }
    let mut acc = Vec::new();
    for k in 2..=6.min(tokens.len()) {
        collect_line_wraps(&tokens, 0, &mut acc, k, 16, &mut cands);
    }
    if cands.is_empty() {
        for k in 2..=6.min(tokens.len()) {
            collect_line_wraps(&tokens, 0, &mut acc, k, 20, &mut cands);
        }
    }
    if cands.is_empty() {
        cands.insert(tokens.join("\n"));
    }

    let mut best_text = flat_name.clone();
    let mut best_mm = f64::NEG_INFINITY;
    for cand in cands {
        let mm = measure_multiline_role_clearance_mm(&cand);
        if mm > best_mm {
            best_mm = mm;
            best_text = cand;
        }
    }

    let rounded_mm = (best_mm * 100.0).round() / 100.0;
    let line_count = best_text.split('\n').count();
    Ok(FormattedCustomRoleText {
        flat_name,
        print_name: best_text,
        min_clearance_mm: rounded_mm,
        safe_margin_mm: DEFAULT_SAFE_MARGIN_MM,
        clearance_status: classify_clearance(rounded_mm, DEFAULT_SAFE_MARGIN_MM),
        line_count,
        preserved_explicit_line_breaks: false,
    })
}
