//! Canonical `Card_N` print-scale (`90,090 / 84,084`) game-face SVG renderer and 16-power
//! style-guide sheet built directly on `lablife_core::card_geometry` and `canonical_theme_catalog()`.

use lablife_core::card_geometry::{
    CARD_BORDER_RATIO, CARD_DEFAULT_INNER_RADIUS, CARD_DEFAULT_OUTER_RADIUS,
    build_rounded_hex_svg_path, build_sector_corridor_paths,
};
use lablife_core::{
    CANONICAL_CORRIDOR_HEX, CANONICAL_INK_HEX, CardNLayoutMetrics, DeckCard, Power,
    build_static_card_geometry, canonical_theme_catalog, power_theme_meta,
};
use std::fmt::Write as _;

const SQRT3: f64 = 1.732_050_807_568_877_2;

pub(crate) fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

pub(crate) fn print_viewbox(outer_radius: f64) -> (f64, f64, f64, f64) {
    let buffer = 1.0 + CARD_BORDER_RATIO;
    let w = outer_radius * buffer * 2.0;
    let h = outer_radius * buffer * SQRT3;
    (-w * 0.5, -h * 0.5, w, h)
}

pub(crate) fn render_card_shell_open(out: &mut String, metrics: &CardNLayoutMetrics) {
    let (vx, vy, vw, vh) = print_viewbox(metrics.outer_radius);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vx:.2} {vy:.2} {vw:.2} {vh:.2}" overflow="visible">"#
    );
    let _ = writeln!(
        out,
        r##"  <defs><mask id="card_mask"><path d="{}" fill="#ffffff"/></mask></defs>"##,
        metrics.inner_mask_path
    );
    let _ = writeln!(
        out,
        r##"  <g id="card_back"><path d="{}" fill="#ffffff"/></g>"##,
        metrics.inner_mask_path
    );
}

pub(crate) fn render_card_shell_close(out: &mut String, metrics: &CardNLayoutMetrics) {
    let bleed_path = build_rounded_hex_svg_path(
        metrics.outer_radius,
        metrics.bleed_corner_radius,
        false,
    );
    let _ = writeln!(
        out,
        r#"  <g id="card_front"><path d="{}" fill="none" stroke="{CANONICAL_INK_HEX}" stroke-width="{:.2}" stroke-linejoin="round"/></g>"#,
        metrics.front_border_path, metrics.front_stroke_width
    );
    let _ = writeln!(
        out,
        r#"  <g id="card_bleed"><path d="{bleed_path}" fill="none" stroke="{CANONICAL_INK_HEX}" stroke-width="{:.2}" stroke-linejoin="round"/></g>"#,
        metrics.bleed_stroke_width
    );
    out.push_str("</svg>\n");
}

/// Renders one canonical `Card_N` game-card face SVG at exact print coordinates (`90,090 / 84,084`).
#[must_use]
pub fn render_game_card_svg(card: &DeckCard) -> String {
    let geom = build_static_card_geometry();
    let m = &geom.print;
    let mut out = String::with_capacity(12_000);
    render_card_shell_open(&mut out, m);

    out.push_str(r#"  <g id="game" mask="url(#card_mask)">"#);
    out.push('\n');

    // 1. Spun 6-sector corridor fills
    out.push_str(r#"    <g id="tiles">"#);
    out.push('\n');
    for (edge_idx, tile) in card.tiles.iter().enumerate() {
        let paths = build_sector_corridor_paths(*tile, edge_idx, CARD_DEFAULT_INNER_RADIUS);
        if paths.is_empty() {
            continue;
        }
        let _ = writeln!(out, r#"      <g id="tile_{edge_idx}">"#);
        for d in paths {
            let _ = writeln!(
                out,
                r#"        <path d="{d}" fill="{CANONICAL_CORRIDOR_HEX}"/>"#
            );
        }
        out.push_str("      </g>\n");
    }
    out.push_str("    </g>\n");

    // 2. Center role hexagon + multi-line role title
    let _ = writeln!(out, r#"    <g id="game_role">"#);
    let _ = writeln!(
        out,
        r##"      <path id="role_hex" d="{}" fill="#ffffff" stroke="{CANONICAL_INK_HEX}" stroke-width="{:.2}" stroke-linejoin="round"/>"##,
        m.role_hex_path, m.role_hex_border_width
    );
    let lines: Vec<&str> = card
        .role_print_name
        .split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let n_lines = lines.len() as f64;
    for (i, line) in lines.iter().enumerate() {
        let cy = (i as f64 - (n_lines - 1.0) * 0.5) * m.role_line_height + m.role_baseline_shift;
        let _ = writeln!(
            out,
            r#"      <text x="0" y="{cy:.2}" fill="{CANONICAL_INK_HEX}" text-anchor="middle" dominant-baseline="middle" font-family="Avenir, Century Gothic, sans-serif" font-size="{:.2}">{}</text>"#,
            m.role_font_size,
            escape_xml(line)
        );
    }
    out.push_str("    </g>\n");

    // 3. Six alternating corner power pentagons with OKLCH fill, title, blurb, and locked vector icon
    let p0 = Power::from_id(&card.powers[0]).unwrap_or(Power::Deviance);
    let p1 = Power::from_id(&card.powers[1]).unwrap_or(Power::Charm);
    let powers = if card.role_spin.is_multiple_of(2) {
        [p0, p1]
    } else {
        [p1, p0]
    };
    out.push_str(r#"    <g id="game_powers">"#);
    out.push('\n');
    for (i, &[vx, vy]) in m.corner_vertices.iter().enumerate() {
        let power = powers[i % 2];
        let meta = power_theme_meta(power);
        let rot = 150.0 + (i as f64) * 60.0;
        let _ = writeln!(
            out,
            r#"      <g id="power_{i}_{}" transform="translate({vx:.2} {vy:.2}) rotate({rot:.1})">"#,
            meta.id
        );
        let _ = writeln!(
            out,
            r#"        <path d="{}" fill="{}" stroke="{CANONICAL_INK_HEX}" stroke-width="{:.2}" stroke-linejoin="round"/>"#,
            m.power_pentagon_path, meta.hex, m.role_hex_border_width
        );
        for g_path in &m.power_shoulder_gusset_paths {
            let _ = writeln!(
                out,
                r#"        <path d="{g_path}" fill="{CANONICAL_INK_HEX}"/>"#
            );
        }
        let _ = writeln!(
            out,
            r#"        <text x="0" y="{:.2}" fill="{CANONICAL_INK_HEX}" text-anchor="middle" dominant-baseline="middle" font-family="Avenir, Century Gothic, sans-serif" font-size="{:.2}" font-weight="600">{}</text>"#,
            m.power_title_baseline_y,
            m.power_title_font_size,
            escape_xml(&meta.display_name.to_ascii_uppercase())
        );
        let _ = writeln!(
            out,
            r#"        <text x="0" y="{:.2}" fill="{CANONICAL_INK_HEX}" text-anchor="middle" dominant-baseline="middle" font-family="Avenir, Century Gothic, sans-serif" font-size="{:.2}">{}</text>"#,
            m.power_blurb_baseline_y,
            m.power_blurb_font_size,
            escape_xml(&meta.blurb.to_ascii_lowercase())
        );
        let _ = writeln!(
            out,
            r#"        <g transform="translate(0 {:.2}) scale({:.2})"><path d="{}" fill="{CANONICAL_INK_HEX}" fill-rule="evenodd"/></g>"#,
            m.power_glyph_cy, m.power_glyph_scale, meta.icon_path
        );
        out.push_str("      </g>\n");
    }
    out.push_str("    </g>\n");
    out.push_str("  </g>\n");

    render_card_shell_close(&mut out, m);
    let _ = CARD_DEFAULT_OUTER_RADIUS;
    out
}

/// Renders a 4x4 printable proof sheet of all 16 canonical power pentagons, OKLCH swatches,
/// blurbs, and locked vector icons.
#[must_use]
pub fn render_style_guide_svg() -> String {
    let geom = build_static_card_geometry();
    let m = &geom.standard;
    let catalog = canonical_theme_catalog();
    let cell_w = 180.0;
    let cell_h = 180.0;
    let width = cell_w * 4.0;
    let height = cell_h * 4.0;

    let mut out = String::with_capacity(16_000);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.1} {height:.1}" width="{width:.0}" height="{height:.0}">"#
    );
    let _ = writeln!(
        out,
        r##"  <rect x="0" y="0" width="{width:.1}" height="{height:.1}" fill="#ffffff"/>"##
    );
    for (idx, meta) in catalog.powers.iter().enumerate() {
        let col = (idx % 4) as f64;
        let row = (idx / 4) as f64;
        let cx = (col + 0.5) * cell_w;
        let cy = (row + 0.68) * cell_h;
        let _ = writeln!(
            out,
            r#"  <g id="style_{}" transform="translate({cx:.2} {cy:.2}) scale(2.0)">"#,
            meta.id
        );
        let _ = writeln!(
            out,
            r#"    <path d="{}" fill="{}" stroke="{CANONICAL_INK_HEX}" stroke-width="{:.2}" stroke-linejoin="round"/>"#,
            m.power_standalone_pentagon_path, meta.hex, m.role_hex_border_width
        );
        let _ = writeln!(
            out,
            r#"    <text x="0" y="{:.2}" fill="{CANONICAL_INK_HEX}" text-anchor="middle" dominant-baseline="middle" font-family="Avenir, Century Gothic, sans-serif" font-size="{:.2}" font-weight="600">{}</text>"#,
            m.power_title_baseline_y,
            m.power_title_font_size,
            escape_xml(&meta.display_name.to_ascii_uppercase())
        );
        let _ = writeln!(
            out,
            r#"    <text x="0" y="{:.2}" fill="{CANONICAL_INK_HEX}" text-anchor="middle" dominant-baseline="middle" font-family="Avenir, Century Gothic, sans-serif" font-size="{:.2}">{}</text>"#,
            m.power_blurb_baseline_y,
            m.power_blurb_font_size,
            escape_xml(&meta.blurb.to_ascii_lowercase())
        );
        let _ = writeln!(
            out,
            r#"    <g transform="translate(0 {:.2}) scale({:.2})"><path d="{}" fill="{CANONICAL_INK_HEX}" fill-rule="evenodd"/></g>"#,
            m.power_glyph_cy, m.power_glyph_scale, meta.icon_path
        );
        out.push_str("  </g>\n");
    }
    out.push_str("</svg>\n");
    out
}
