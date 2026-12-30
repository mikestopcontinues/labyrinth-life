//! Read-only icon readability & informational rotational-geometry auditor (`Card_N`).
//!
//! Under the Universal-Design Craft Standard:
//! - **Readability gates** check real legibility: `WCAG >= 7.0:1` AAA black-on-fill contrast
//!   and balanced ink coverage (`[0.20, 0.45]`) so bold icons stay crisp in print.
//! - **Machado 2009 CVD diagnostics** are computed directly from live canonical OKLCH colors
//!   across **both** mild anomalous trichromacy (`severity = 0.5`) and severe dichromacy
//!   (`severity = 1.0`), replacing stale hardcoded pair lists.
//! - **32x32 rotational pixel-IoU** is strictly an **informational geometric diagnostic** —
//!   never a mutation gate for semantically distinct subjects (such as lips vs. eye).

pub mod cvd;
mod svg_path;

pub use cvd::{
    CanonicalCvdDiagnostics, CvdMode, CvdModeReport, CvdPairDelta, MILD_CVD_SEVERITY,
    SEVERE_CVD_SEVERITY, ciede2000, evaluate_canonical_cvd_diagnostics, oklch_to_linear_srgb,
};
pub use svg_path::{ParsedSvgSegment, parse_svg_path_segments, transform_svg_path_uniform};

use lablife_core::canonical_theme_catalog;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use svg_path::flatten_svg_subpaths;

pub const HEX_ROTATION_DEGREES: [u16; 6] = [0, 60, 120, 180, 240, 300];
pub const MIN_WCAG_AAA_BLACK_CONTRAST: f64 = 7.0;
pub const MIN_BALANCED_INK_RATIO: f64 = 0.20;
pub const MAX_BALANCED_INK_RATIO: f64 = 0.45;
const RASTER_GRID: usize = 32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlyphPairRotationalSimilarity {
    pub power_a: String,
    pub power_b: String,
    pub max_rotational_iou: f64,
    pub worst_relative_rotation_deg: u16,
    pub is_mild_red_green_cvd_pair: bool,
    pub is_severe_red_green_cvd_pair: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlyphOpticalMeta {
    pub power: String,
    pub ink_coverage_ratio: f64,
    pub black_on_fill_wcag_contrast: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconReadabilityGate {
    pub min_wcag_black_contrast: f64,
    pub wcag_aaa_passed: bool,
    pub min_ink_coverage_ratio: f64,
    pub max_ink_coverage_ratio: f64,
    pub ink_balance_passed: bool,
    pub triple_coding_note: String,
    pub passed: bool,
}

#[derive(Debug, Clone)]
pub struct RasterizedGlyphRotations {
    pub power: String,
    pub blurred_rotation_masks: [Vec<f64>; 6],
    pub sharp_upright_ink_ratio: f64,
    pub black_on_fill_wcag_contrast: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconSystemAuditReport {
    pub generated_at: String,
    pub visual_baseline: String,
    pub total_glyphs: usize,
    pub total_pairs_evaluated: usize,
    pub total_rotated_comparisons: usize,
    pub readability_gate_passed: bool,
    pub readability_gate: IconReadabilityGate,
    pub informational_geometric_iou_note: String,
    pub max_pairwise_rotational_iou: f64,
    pub max_mild_cvd_pair_rotational_iou: f64,
    pub max_severe_cvd_pair_rotational_iou: f64,
    pub pairs_above_point60_threshold: usize,
    pub min_wcag_black_contrast_across_16_colors: f64,
    pub srgb_gamut_outliers: Vec<String>,
    pub cvd_diagnostics: Vec<CvdModeReport>,
    pub glyphs: Vec<GlyphOpticalMeta>,
    pub top_closest_pairs: Vec<GlyphPairRotationalSimilarity>,
    pub mild_cvd_pair_checks: Vec<GlyphPairRotationalSimilarity>,
    pub severe_cvd_pair_checks: Vec<GlyphPairRotationalSimilarity>,
}

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn point_in_evenodd(x: f64, y: f64, subpaths: &[Vec<[f64; 2]>]) -> bool {
    let mut inside = false;
    for poly in subpaths {
        let n = poly.len();
        if n < 3 {
            continue;
        }
        let mut j = n - 1;
        for i in 0..n {
            let [xi, yi] = poly[i];
            let [xj, yj] = poly[j];
            if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi) {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
}

fn gaussian_blur_3x3(grid: &[f64], size: usize) -> Vec<f64> {
    let mut out = vec![0.0; size * size];
    let k = [0.25, 0.5, 0.25];
    let mut tmp = vec![0.0; size * size];
    for y in 0..size {
        for x in 0..size {
            let mut acc = 0.0;
            for (di, &w) in [-1isize, 0, 1].iter().zip(&k) {
                let sx = (x as isize + di).clamp(0, (size - 1) as isize) as usize;
                acc += w * grid[y * size + sx];
            }
            tmp[y * size + x] = acc;
        }
    }
    for y in 0..size {
        for x in 0..size {
            let mut acc = 0.0;
            for (di, &w) in [-1isize, 0, 1].iter().zip(&k) {
                let sy = (y as isize + di).clamp(0, (size - 1) as isize) as usize;
                acc += w * tmp[sy * size + x];
            }
            out[y * size + x] = acc;
        }
    }
    out
}

/// Rasterizes an SVG icon path across all 6 hex rotations (`0..300` deg) on a `32x32` grid
/// (2x2 supersampling + 3x3 Gaussian blur for informational geometric overlap inspection).
#[must_use]
pub fn rasterize_svg_path_rotations(
    power: &str,
    svg_path_d: &str,
    black_on_fill_wcag_contrast: f64,
) -> RasterizedGlyphRotations {
    let subpaths = flatten_svg_subpaths(svg_path_d);
    let mut sharp_ratio = 0.0;
    let masks: [Vec<f64>; 6] = std::array::from_fn(|rot_idx| {
        let deg = f64::from(HEX_ROTATION_DEGREES[rot_idx]);
        let (sin_r, cos_r) = (-deg.to_radians()).sin_cos();
        let mut sharp = vec![0.0; RASTER_GRID * RASTER_GRID];
        let mut ink_sum = 0.0;
        for py in 0..RASTER_GRID {
            for px in 0..RASTER_GRID {
                let mut hits = 0.0;
                for sy in [0.25, 0.75] {
                    for sx in [0.25, 0.75] {
                        let gx = ((px as f64 + sx) / (RASTER_GRID as f64)) * 2.0 - 1.0;
                        let gy = ((py as f64 + sy) / (RASTER_GRID as f64)) * 2.0 - 1.0;
                        let rx = gx * cos_r - gy * sin_r;
                        let ry = gx * sin_r + gy * cos_r;
                        if point_in_evenodd(rx, ry, &subpaths) {
                            hits += 0.25;
                        }
                    }
                }
                sharp[py * RASTER_GRID + px] = hits;
                ink_sum += hits;
            }
        }
        if rot_idx == 0 {
            sharp_ratio = ink_sum / ((RASTER_GRID * RASTER_GRID) as f64);
        }
        gaussian_blur_3x3(&sharp, RASTER_GRID)
    });

    RasterizedGlyphRotations {
        power: power.to_owned(),
        blurred_rotation_masks: masks,
        sharp_upright_ink_ratio: sharp_ratio,
        black_on_fill_wcag_contrast,
    }
}

/// Computes fuzzy pixel Intersection-over-Union (`[0, 1]`) between two `[0, 1]` ink masks.
#[must_use]
pub fn compute_fuzzy_mask_iou(mask_a: &[f64], mask_b: &[f64]) -> f64 {
    let mut inter = 0.0;
    let mut union = 0.0;
    for (&a, &b) in mask_a.iter().zip(mask_b.iter()) {
        inter += a.min(b);
        union += a.max(b);
    }
    if union > 0.0 { inter / union } else { 0.0 }
}

fn srgb_channel_linear(c8: u8) -> f64 {
    let s = f64::from(c8) / 255.0;
    if s <= 0.03928 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn wcag_contrast_black_on_hex(hex: &str) -> f64 {
    let clean = hex.trim_start_matches('#');
    if clean.len() != 6 {
        return 1.0;
    }
    let Ok(r) = u8::from_str_radix(&clean[0..2], 16) else {
        return 1.0;
    };
    let Ok(g) = u8::from_str_radix(&clean[2..4], 16) else {
        return 1.0;
    };
    let Ok(b) = u8::from_str_radix(&clean[4..6], 16) else {
        return 1.0;
    };
    let lum = 0.2126 * srgb_channel_linear(r)
        + 0.7152 * srgb_channel_linear(g)
        + 0.0722 * srgb_channel_linear(b);
    (lum + 0.05) / 0.05
}

fn contains_pair(set: &BTreeSet<(String, String)>, a: &str, b: &str) -> bool {
    if a <= b {
        set.contains(&(a.to_owned(), b.to_owned()))
    } else {
        set.contains(&(b.to_owned(), a.to_owned()))
    }
}

fn build_report_inner(
    glyphs: &[RasterizedGlyphRotations],
    mild_rg_pairs: &BTreeSet<(String, String)>,
    severe_rg_pairs: &BTreeSet<(String, String)>,
    cvd_diagnostics: Vec<CvdModeReport>,
    srgb_gamut_outliers: Vec<String>,
    generated_at: &str,
) -> IconSystemAuditReport {
    let mut pair_results = Vec::new();
    for i in 0..glyphs.len() {
        for j in (i + 1)..glyphs.len() {
            let ga = &glyphs[i];
            let gb = &glyphs[j];
            let mask_a0 = &ga.blurred_rotation_masks[0];
            let mut best_iou = 0.0;
            let mut worst_deg = 0u16;
            for (r, &deg) in HEX_ROTATION_DEGREES.iter().enumerate() {
                let iou = compute_fuzzy_mask_iou(mask_a0, &gb.blurred_rotation_masks[r]);
                if iou > best_iou {
                    best_iou = iou;
                    worst_deg = deg;
                }
            }
            let is_mild = contains_pair(mild_rg_pairs, &ga.power, &gb.power);
            let is_severe = contains_pair(severe_rg_pairs, &ga.power, &gb.power);
            pair_results.push(GlyphPairRotationalSimilarity {
                power_a: ga.power.clone(),
                power_b: gb.power.clone(),
                max_rotational_iou: round4(best_iou),
                worst_relative_rotation_deg: worst_deg,
                is_mild_red_green_cvd_pair: is_mild,
                is_severe_red_green_cvd_pair: is_severe,
            });
        }
    }
    pair_results.sort_by(|a, b| b.max_rotational_iou.total_cmp(&a.max_rotational_iou));

    let max_iou = pair_results.first().map_or(0.0, |p| p.max_rotational_iou);
    let mild_pairs: Vec<GlyphPairRotationalSimilarity> = pair_results
        .iter()
        .filter(|p| p.is_mild_red_green_cvd_pair)
        .cloned()
        .collect();
    let severe_pairs: Vec<GlyphPairRotationalSimilarity> = pair_results
        .iter()
        .filter(|p| p.is_severe_red_green_cvd_pair)
        .cloned()
        .collect();
    let max_mild_iou = mild_pairs.first().map_or(0.0, |p| p.max_rotational_iou);
    let max_severe_iou = severe_pairs.first().map_or(0.0, |p| p.max_rotational_iou);
    let over_60 = pair_results
        .iter()
        .filter(|p| p.max_rotational_iou > 0.60)
        .count();

    let min_contrast = glyphs
        .iter()
        .map(|g| g.black_on_fill_wcag_contrast)
        .fold(f64::INFINITY, f64::min);
    let min_contrast_r = if min_contrast.is_finite() {
        round4(min_contrast)
    } else {
        0.0
    };
    let min_ink = glyphs
        .iter()
        .map(|g| g.sharp_upright_ink_ratio)
        .fold(f64::INFINITY, f64::min);
    let max_ink = glyphs
        .iter()
        .map(|g| g.sharp_upright_ink_ratio)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_ink_r = if min_ink.is_finite() {
        round4(min_ink)
    } else {
        0.0
    };
    let max_ink_r = if max_ink.is_finite() {
        round4(max_ink)
    } else {
        0.0
    };

    let wcag_aaa_passed = !glyphs.is_empty() && min_contrast_r >= MIN_WCAG_AAA_BLACK_CONTRAST;
    let ink_balance_passed = !glyphs.is_empty()
        && min_ink_r >= MIN_BALANCED_INK_RATIO
        && max_ink_r <= MAX_BALANCED_INK_RATIO;
    let readability_gate_passed = wcag_aaa_passed && ink_balance_passed;

    let readability_gate = IconReadabilityGate {
        min_wcag_black_contrast: min_contrast_r,
        wcag_aaa_passed,
        min_ink_coverage_ratio: min_ink_r,
        max_ink_coverage_ratio: max_ink_r,
        ink_balance_passed,
        triple_coding_note:
            "Every Card_N power is triple-coded (OKLCH fill + bold icon silhouette + power name); \
             color-only CVD deltaE pairs are informational context, not standalone failure gates."
                .to_owned(),
        passed: readability_gate_passed,
    };

    let glyph_metas = glyphs
        .iter()
        .map(|g| GlyphOpticalMeta {
            power: g.power.clone(),
            ink_coverage_ratio: round4(g.sharp_upright_ink_ratio),
            black_on_fill_wcag_contrast: round4(g.black_on_fill_wcag_contrast),
        })
        .collect();

    IconSystemAuditReport {
        generated_at: generated_at.to_owned(),
        visual_baseline: "Card_N (T2b_trim_outer_bare_icons)".to_owned(),
        total_glyphs: glyphs.len(),
        total_pairs_evaluated: pair_results.len(),
        total_rotated_comparisons: pair_results.len() * HEX_ROTATION_DEGREES.len(),
        readability_gate_passed,
        readability_gate,
        informational_geometric_iou_note:
            "Informational only: 32x32 binary rotational pixel-IoU does not measure semantic \
             icon distinctiveness (e.g., lips vs. eye) and must never gate icon mutations."
                .to_owned(),
        max_pairwise_rotational_iou: max_iou,
        max_mild_cvd_pair_rotational_iou: max_mild_iou,
        max_severe_cvd_pair_rotational_iou: max_severe_iou,
        pairs_above_point60_threshold: over_60,
        min_wcag_black_contrast_across_16_colors: min_contrast_r,
        srgb_gamut_outliers,
        cvd_diagnostics,
        glyphs: glyph_metas,
        top_closest_pairs: pair_results.into_iter().take(15).collect(),
        mild_cvd_pair_checks: mild_pairs,
        severe_cvd_pair_checks: severe_pairs,
    }
}

/// Evaluates all `C(N, 2)` glyph pairs across all `6` hex orientations (`0°..300°`) using caller-
/// supplied severe CVD pairs (for unit tests or custom palettes).
#[must_use]
pub fn evaluate_icon_system_orthogonality<S: std::hash::BuildHasher>(
    glyphs: &[RasterizedGlyphRotations],
    severe_red_green_cvd_pairs: &HashSet<(String, String), S>,
    generated_at: &str,
) -> IconSystemAuditReport {
    let severe_set: BTreeSet<(String, String)> = severe_red_green_cvd_pairs
        .iter()
        .map(|(a, b)| {
            if a <= b {
                (a.clone(), b.clone())
            } else {
                (b.clone(), a.clone())
            }
        })
        .collect();
    build_report_inner(
        glyphs,
        &BTreeSet::new(),
        &severe_set,
        Vec::new(),
        Vec::new(),
        generated_at,
    )
}

/// Audits all 16 canonical locked icons from `lablife_core::canonical_theme_catalog()` with live
/// computed Machado 2009 mild (`0.5`) and severe (`1.0`) CVD diagnostics.
#[must_use]
pub fn evaluate_canonical_icon_system(generated_at: &str) -> IconSystemAuditReport {
    let catalog = canonical_theme_catalog();
    let glyphs: Vec<RasterizedGlyphRotations> = catalog
        .powers
        .iter()
        .map(|p| {
            let wcag = wcag_contrast_black_on_hex(p.hex);
            rasterize_svg_path_rotations(p.id, p.icon_path, wcag)
        })
        .collect();
    let cvd_diag = evaluate_canonical_cvd_diagnostics();
    build_report_inner(
        &glyphs,
        &cvd_diag.mild_red_green_pairs_under_6,
        &cvd_diag.severe_red_green_pairs_under_6,
        cvd_diag.modes,
        cvd_diag.srgb_gamut_outliers,
        generated_at,
    )
}
