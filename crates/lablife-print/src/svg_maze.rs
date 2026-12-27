//! Print-scale (`90,090 / 84,084`) maze-back SVG renderer with exact outlined `"labyrinth life"`
//! Avenir Medium wordmark, missing-2-chip i-tittle dots, 6 corner chips, and rounded corridor paths.

use crate::error::{PrintError, PrintResult};
use crate::layout::{ChipLoop, MAZE_CHIPS};
use crate::maze::GeneratedMazeCard;
use crate::svg_game::{render_card_shell_close, render_card_shell_open};
use lablife_core::card_geometry::get_card_hex_points;
use lablife_core::{CANONICAL_CORRIDOR_HEX, CANONICAL_INK_HEX, build_static_card_geometry};
use std::fmt::Write as _;

const MAZE_STROKE_RATIO: f64 = 0.01875 * 1.5;
const DOT_RADIUS_U: f64 = 0.366;
const DOT_LABYRINTH_POS: [f64; 2] = [-1.634, -1.411];
const DOT_LIFE_POS: [f64; 2] = [6.503, -1.411];

const WORDMARK_LABYRINTH_D: &str = "M0.278 -2.797L0.611 -2.797L0.611 0L0.278 0ZM1.147 -1.539Q1.288 -1.669 1.473 -1.734Q1.658 -1.798 1.843 -1.798Q2.035 -1.798 2.174 -1.75Q2.313 -1.702 2.402 -1.621Q2.49 -1.539 2.533 -1.434Q2.575 -1.328 2.575 -1.214L2.575 -0.318Q2.575 -0.226 2.579 -0.148Q2.583 -0.07 2.59 0L2.294 0Q2.283 -0.133 2.283 -0.266L2.276 -0.266Q2.165 -0.096 2.013 -0.026Q1.861 0.044 1.661 0.044Q1.539 0.044 1.428 0.011Q1.317 -0.022 1.234 -0.089Q1.151 -0.155 1.103 -0.253Q1.055 -0.352 1.055 -0.481Q1.055 -0.651 1.13 -0.766Q1.206 -0.881 1.338 -0.953Q1.469 -1.025 1.645 -1.056Q1.821 -1.088 2.02 -1.088L2.265 -1.088L2.265 -1.162Q2.265 -1.229 2.239 -1.295Q2.213 -1.362 2.161 -1.415Q2.109 -1.469 2.031 -1.5Q1.954 -1.532 1.846 -1.532Q1.75 -1.532 1.678 -1.513Q1.606 -1.495 1.547 -1.467Q1.488 -1.439 1.439 -1.402Q1.391 -1.365 1.347 -1.332ZM2.087 -0.844Q1.969 -0.844 1.845 -0.831Q1.721 -0.818 1.619 -0.781Q1.517 -0.744 1.452 -0.677Q1.388 -0.611 1.388 -0.507Q1.388 -0.355 1.489 -0.289Q1.591 -0.222 1.765 -0.222Q1.902 -0.222 1.998 -0.268Q2.094 -0.315 2.154 -0.389Q2.213 -0.463 2.239 -0.553Q2.265 -0.644 2.265 -0.733L2.265 -0.844ZM3.06 -2.797L3.393 -2.797L3.393 -1.502L3.401 -1.502Q3.489 -1.639 3.656 -1.719Q3.822 -1.798 4.011 -1.798Q4.215 -1.798 4.379 -1.728Q4.544 -1.658 4.661 -1.534Q4.777 -1.41 4.84 -1.241Q4.903 -1.073 4.903 -0.877Q4.903 -0.681 4.84 -0.514Q4.777 -0.348 4.661 -0.222Q4.544 -0.096 4.379 -0.026Q4.215 0.044 4.011 0.044Q3.834 0.044 3.665 -0.033Q3.497 -0.111 3.401 -0.252L3.393 -0.252L3.393 0L3.06 0ZM3.97 -0.266Q4.104 -0.266 4.211 -0.313Q4.318 -0.359 4.392 -0.438Q4.466 -0.518 4.507 -0.631Q4.548 -0.744 4.548 -0.877Q4.548 -1.01 4.507 -1.123Q4.466 -1.236 4.392 -1.315Q4.318 -1.395 4.211 -1.441Q4.104 -1.488 3.97 -1.488Q3.837 -1.488 3.73 -1.441Q3.623 -1.395 3.549 -1.315Q3.475 -1.236 3.434 -1.123Q3.393 -1.01 3.393 -0.877Q3.393 -0.744 3.434 -0.631Q3.475 -0.518 3.549 -0.438Q3.623 -0.359 3.73 -0.313Q3.837 -0.266 3.97 -0.266ZM5.11 -1.754L5.495 -1.754L6.017 -0.385L6.024 -0.385L6.52 -1.754L6.879 -1.754L6.046 0.377Q6.002 0.492 5.954 0.587Q5.906 0.681 5.839 0.747Q5.773 0.814 5.678 0.851Q5.584 0.888 5.447 0.888Q5.373 0.888 5.297 0.879Q5.221 0.87 5.151 0.84L5.192 0.537Q5.291 0.577 5.391 0.577Q5.469 0.577 5.523 0.557Q5.576 0.537 5.615 0.498Q5.654 0.459 5.68 0.407Q5.706 0.355 5.732 0.289L5.839 0.011ZM7.171 -1.754L7.504 -1.754L7.504 -1.484L7.512 -1.484Q7.545 -1.554 7.6 -1.611Q7.656 -1.669 7.724 -1.71Q7.793 -1.75 7.874 -1.774Q7.956 -1.798 8.037 -1.798Q8.119 -1.798 8.185 -1.776L8.17 -1.417Q8.13 -1.428 8.089 -1.436Q8.048 -1.443 8.007 -1.443Q7.763 -1.443 7.634 -1.306Q7.504 -1.169 7.504 -0.881L7.504 0L7.171 0ZM8.64 -1.754L8.973 -1.754L8.973 0L8.64 0ZM9.576 -1.754L9.909 -1.754L9.909 -1.484L9.917 -1.484Q9.98 -1.624 10.135 -1.711Q10.291 -1.798 10.494 -1.798Q10.62 -1.798 10.736 -1.76Q10.853 -1.721 10.94 -1.639Q11.027 -1.558 11.079 -1.43Q11.131 -1.303 11.131 -1.129L11.131 0L10.798 0L10.798 -1.036Q10.798 -1.158 10.764 -1.245Q10.731 -1.332 10.675 -1.386Q10.62 -1.439 10.548 -1.463Q10.476 -1.488 10.398 -1.488Q10.294 -1.488 10.205 -1.454Q10.117 -1.421 10.05 -1.349Q9.983 -1.277 9.946 -1.166Q9.909 -1.055 9.909 -0.903L9.909 0L9.576 0ZM12.574 -1.465L12.096 -1.465L12.096 -0.67Q12.096 -0.596 12.1 -0.524Q12.104 -0.451 12.128 -0.394Q12.152 -0.337 12.202 -0.302Q12.252 -0.266 12.348 -0.266Q12.407 -0.266 12.47 -0.278Q12.533 -0.289 12.585 -0.318L12.585 -0.015Q12.526 0.019 12.431 0.031Q12.337 0.044 12.285 0.044Q12.093 0.044 11.987 -0.009Q11.882 -0.063 11.832 -0.148Q11.782 -0.233 11.773 -0.339Q11.763 -0.444 11.763 -0.551L11.763 -1.465L11.378 -1.465L11.378 -1.754L11.763 -1.754L11.763 -2.246L12.096 -2.246L12.096 -1.754L12.574 -1.754ZM13.003 -2.797L13.336 -2.797L13.336 -1.484L13.343 -1.484Q13.406 -1.624 13.562 -1.711Q13.717 -1.798 13.921 -1.798Q14.046 -1.798 14.163 -1.76Q14.28 -1.721 14.366 -1.639Q14.453 -1.558 14.505 -1.43Q14.557 -1.303 14.557 -1.129L14.557 0L14.224 0L14.224 -1.036Q14.224 -1.158 14.191 -1.245Q14.157 -1.332 14.102 -1.386Q14.046 -1.439 13.974 -1.463Q13.902 -1.488 13.824 -1.488Q13.721 -1.488 13.632 -1.454Q13.543 -1.421 13.477 -1.349Q13.41 -1.277 13.373 -1.166Q13.336 -1.055 13.336 -0.903L13.336 0L13.003 0Z";

const WORDMARK_LIFE_D: &str = "M0.278 -2.797L0.611 -2.797L0.611 0L0.278 0ZM1.24 -1.754L1.573 -1.754L1.573 0L1.24 0ZM2.305 -1.465L1.928 -1.465L1.928 -1.754L2.305 -1.754L2.305 -2.146Q2.305 -2.498 2.44 -2.67Q2.575 -2.842 2.905 -2.842Q2.96 -2.842 3.021 -2.838Q3.082 -2.834 3.153 -2.816L3.116 -2.52Q3.068 -2.538 3.023 -2.546Q2.979 -2.553 2.927 -2.553Q2.834 -2.553 2.779 -2.525Q2.723 -2.498 2.692 -2.446Q2.661 -2.394 2.651 -2.322Q2.642 -2.25 2.642 -2.157L2.642 -1.754L3.038 -1.754L3.038 -1.465L2.638 -1.465L2.638 0L2.305 0ZM3.66 -0.755Q3.66 -0.64 3.71 -0.546Q3.76 -0.451 3.841 -0.385Q3.922 -0.318 4.03 -0.281Q4.137 -0.244 4.252 -0.244Q4.407 -0.244 4.522 -0.316Q4.637 -0.389 4.733 -0.507L4.984 -0.315Q4.707 0.044 4.207 0.044Q4 0.044 3.832 -0.026Q3.663 -0.096 3.547 -0.22Q3.43 -0.344 3.367 -0.512Q3.304 -0.681 3.304 -0.877Q3.304 -1.073 3.373 -1.241Q3.441 -1.41 3.562 -1.534Q3.682 -1.658 3.848 -1.728Q4.015 -1.798 4.211 -1.798Q4.444 -1.798 4.605 -1.717Q4.766 -1.636 4.87 -1.504Q4.973 -1.373 5.019 -1.208Q5.066 -1.043 5.066 -0.873L5.066 -0.755ZM4.711 -1.021Q4.707 -1.132 4.675 -1.225Q4.644 -1.317 4.581 -1.386Q4.518 -1.454 4.424 -1.493Q4.329 -1.532 4.204 -1.532Q4.081 -1.532 3.98 -1.486Q3.878 -1.439 3.808 -1.365Q3.737 -1.291 3.698 -1.201Q3.66 -1.11 3.66 -1.021Z";

/// Returns the two maze chip IDs missing from a card's 6-chip corner loop (sorted ascending).
pub fn missing_maze_chips(chip_loop: ChipLoop) -> PrintResult<[u8; 2]> {
    let mut missing = Vec::with_capacity(2);
    for chip in &MAZE_CHIPS {
        if !chip_loop.contains(&chip.id) {
            missing.push(chip.id);
        }
    }
    if missing.len() != 2 {
        return Err(PrintError::InvalidConfig(format!(
            "expected exactly 2 missing maze chips, found {}",
            missing.len()
        )));
    }
    Ok([missing[0], missing[1]])
}

/// Renders one print-scale (`90,090 / 84,084`) maze-back SVG card.
pub fn render_maze_card_svg(card: &GeneratedMazeCard) -> PrintResult<String> {
    let geom = build_static_card_geometry();
    let m = &geom.print;
    let u = m.inner_radius / 24.0;
    let stroke_w = m.inner_radius * MAZE_STROKE_RATIO;
    let [dot_lab_id, dot_life_id] = missing_maze_chips(card.chip_loop)?;
    let dot_lab_hex = MAZE_CHIPS[usize::from(dot_lab_id)].maze_hex;
    let dot_life_hex = MAZE_CHIPS[usize::from(dot_life_id)].maze_hex;

    let mut out = String::with_capacity(24_000);
    render_card_shell_open(&mut out, m);

    out.push_str(r#"  <g id="maze" mask="url(#card_mask)">"#);
    out.push('\n');

    // 1. Maze corridor paths
    if !card.segments.is_empty() {
        let mut d = String::with_capacity(card.segments.len() * 28);
        for (i, seg) in card.segments.iter().enumerate() {
            if i > 0 {
                d.push(' ');
            }
            let _ = write!(
                d,
                "M {:.2} {:.2} L {:.2} {:.2}",
                seg.x1 * u,
                seg.y1 * u,
                seg.x2 * u,
                seg.y2 * u
            );
        }
        let _ = writeln!(
            out,
            r#"    <g id="maze-paths"><path d="{d}" fill="none" stroke="{CANONICAL_CORRIDOR_HEX}" stroke-width="{stroke_w:.2}" stroke-linecap="round" stroke-linejoin="round"/></g>"#
        );
    }

    // 2. Six corner maze alignment chips at radius 21u
    let chip_r = (u * 2.0) / 3.0;
    let chip_pts = get_card_hex_points(u * 21.0, false);
    out.push_str(r#"    <g id="maze-chips">"#);
    out.push('\n');
    for (i, &[cx, cy]) in chip_pts.iter().enumerate() {
        let chip_id = usize::from(card.chip_loop[i]);
        let fill_hex = MAZE_CHIPS
            .get(chip_id)
            .map_or(CANONICAL_INK_HEX, |c| c.maze_hex);
        let _ = writeln!(
            out,
            r#"      <circle id="maze-chip-{i}" cx="{cx:.2}" cy="{cy:.2}" r="{chip_r:.2}" fill="{fill_hex}"/>"#
        );
    }
    out.push_str("    </g>\n");

    // 3. Center rotated "labyrinth life" wordmark + missing-2-chip i-tittle dots
    let rot_deg = u16::from(card.logo_spin) * 60;
    let transform = if rot_deg == 0 {
        format!("scale({u:.4})")
    } else {
        format!("rotate({rot_deg}) scale({u:.4})")
    };
    let _ = writeln!(out, r#"    <g id="maze-logo" transform="{transform}">"#);
    let _ = writeln!(out, r#"      <g id="wordmark">"#);
    let _ = writeln!(
        out,
        r##"        <path d="{WORDMARK_LABYRINTH_D}" transform="translate(-10.44 1.094)" fill="#000000"/>"##
    );
    let _ = writeln!(
        out,
        r#"        <circle id="dot-labyrinth" cx="{:.3}" cy="{:.3}" r="{DOT_RADIUS_U:.3}" fill="{dot_lab_hex}"/>"#,
        DOT_LABYRINTH_POS[0], DOT_LABYRINTH_POS[1]
    );
    let _ = writeln!(
        out,
        r##"        <path d="{WORDMARK_LIFE_D}" transform="translate(5.097 1.094)" fill="#000000"/>"##
    );
    let _ = writeln!(
        out,
        r#"        <circle id="dot-life" cx="{:.3}" cy="{:.3}" r="{DOT_RADIUS_U:.3}" fill="{dot_life_hex}"/>"#,
        DOT_LIFE_POS[0], DOT_LIFE_POS[1]
    );
    out.push_str("      </g>\n    </g>\n");

    out.push_str("  </g>\n");
    render_card_shell_close(&mut out, m);
    Ok(out)
}
