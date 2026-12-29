//! Analytical print-scale `Card_N` Role Hexagon text clearance & auto-line-wrap solver
//! built directly on `lablife_core::card_geometry::build_static_card_geometry().print`
//! (`90,090 / 84,084` exact print coordinates, zero native C/sharp dependencies).

use crate::error::{JuryError, JuryResult};
use lablife_core::build_static_card_geometry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MM_PER_PRINT_UNIT: f64 = 88.9 / 180_180.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormattedCustomRoleText {
    pub flat_name: String,
    pub print_name: String,
    pub min_clearance_mm: f64,
    pub line_count: usize,
    pub preserved_explicit_line_breaks: bool,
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
///
/// - `a' = R * sqrt(3)/2 - half_stroke` (inner apothem to vertical walls `x = ±a'`)
/// - `R' = a' / (sqrt(3)/2)` (inner circumradius to top/bottom apices `y = ±R'`)
/// - For `|y| <= R'/2`: vertical wall at `x = ±a'`
/// - For `R'/2 < |y| <= R'`: slanted edges `x = ±(R' - |y|) * sqrt(3)`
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

/// Exact minimum signed perpendicular distance from symmetric point `(±half_w, y)` to all 6
/// inner edges of the pointy-top regular hexagon (`a' = R * sqrt(3)/2 - half_stroke`).
///
/// The 6 outward unit edge normals are `(±1, 0)` and `(±1/2, ±sqrt(3)/2)`.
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

    let line_count = best_text.split('\n').count();
    Ok(FormattedCustomRoleText {
        flat_name,
        print_name: best_text,
        min_clearance_mm: (best_mm * 100.0).round() / 100.0,
        line_count,
        preserved_explicit_line_breaks: false,
    })
}
