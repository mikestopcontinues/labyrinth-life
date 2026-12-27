#![allow(clippy::needless_range_loop, clippy::suboptimal_flops)]

use crate::deck::TileType;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub type CardPoint = [f64; 2];

pub const CARD_DEFAULT_OUTER_RADIUS: f64 = 90_090.0;
pub const CARD_DEFAULT_INNER_RADIUS: f64 = 84_084.0;
pub const CARD_BORDER_RATIO: f64 = 2.0 / 30.0;
pub const CARD_INNER_CORNER_RATIO: f64 = (0.01875 * 1.5) / 2.0;
pub const CARD_CORRIDOR_STROKE_RATIO: f64 = 0.01875 * 1.25;
pub const CARD_PATH_BUFFER: f64 = 1.0 + 0.0625 * 1.25;
pub const CARD_HEX_SIZE_RATIO: f64 = 0.75;
pub const CARD_HEX_BORDER_RATIO: f64 = 0.025;

pub const CARD_OUTER_R: f64 = 100.0;
pub const CARD_INNER_R: f64 =
    CARD_OUTER_R * (CARD_DEFAULT_INNER_RADIUS / CARD_DEFAULT_OUTER_RADIUS);

const SQRT3: f64 = 1.732_050_807_568_877_2;
const INV_SQRT3: f64 = 1.0 / SQRT3;

fn fmt_num(n: f64) -> String {
    let rounded = (n * 10_000.0).round() / 10_000.0;
    let clean = if rounded == 0.0 { 0.0 } else { rounded };
    format!("{clean}")
}

fn deg_to_rad(deg: f64) -> f64 {
    deg.to_radians()
}

fn pt_dist(a: CardPoint, b: CardPoint) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn pt_travel(a: CardPoint, b: CardPoint, ratio: f64) -> CardPoint {
    [a[0] + (b[0] - a[0]) * ratio, a[1] + (b[1] - a[1]) * ratio]
}

fn pt_mean2(a: CardPoint, b: CardPoint) -> CardPoint {
    [f64::midpoint(a[0], b[0]), f64::midpoint(a[1], b[1])]
}

fn pt_mean3(a: CardPoint, b: CardPoint, c: CardPoint) -> CardPoint {
    [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0]
}

fn line_extend_by(a: CardPoint, b: CardPoint, d: f64) -> CardPoint {
    let dist = pt_dist(a, b);
    pt_travel(a, b, (dist + d) / dist)
}

fn pyth_leg(leg: f64, hyp: f64) -> f64 {
    (hyp * hyp - leg * leg).max(0.0).sqrt()
}

fn is_origin_pt(pt: CardPoint, eps: f64) -> bool {
    pt[0].abs() <= eps && pt[1].abs() <= eps
}

pub fn get_card_hex_points(radius: f64, pointy_top: bool) -> [CardPoint; 6] {
    let start_deg = if pointy_top { -90.0 } else { 240.0 };
    let mut out = [[0.0; 2]; 6];
    for i in 0..6 {
        let rad = deg_to_rad(start_deg + (i as f64) * 60.0);
        out[i] = [radius * rad.cos(), radius * rad.sin()];
    }
    out
}

/// Exact analytical rounded-corner regular hexagon SVG path (`120°` circular-arc fillets).
pub fn build_rounded_hex_svg_path(radius: f64, corner_radius: f64, pointy_top: bool) -> String {
    let pts = get_card_hex_points(radius, pointy_top);
    let mut out = String::new();
    if corner_radius <= 1e-5 {
        for (i, [x, y]) in pts.iter().enumerate() {
            let cmd = if i == 0 { "M" } else { " L" };
            let _ = write!(out, "{cmd} {} {}", fmt_num(*x), fmt_num(*y));
        }
        out.push_str(" Z");
        return out;
    }
    let max_fillet = (radius * SQRT3) * 0.5;
    let r_eff = corner_radius.min(max_fillet);
    let setback = r_eff * INV_SQRT3;
    for i in 0..6 {
        let prev = pts[(i + 5) % 6];
        let curr = pts[i];
        let next = pts[(i + 1) % 6];
        let p_in = pt_travel(curr, prev, setback / pt_dist(curr, prev));
        let p_out = pt_travel(curr, next, setback / pt_dist(curr, next));
        if i > 0 {
            out.push(' ');
        }
        let cmd = if i == 0 { "M" } else { "L" };
        let _ = write!(
            out,
            "{cmd} {} {} A {} {} 0 0 1 {} {}",
            fmt_num(p_in[0]),
            fmt_num(p_in[1]),
            fmt_num(r_eff),
            fmt_num(r_eff),
            fmt_num(p_out[0]),
            fmt_num(p_out[1])
        );
    }
    out.push_str(" Z");
    out
}

/// Offsets each polygon edge `i` inward by `edge_insets[i]` and fillets each vertex `i`
/// with an exact tangent circular arc of radius `vertex_radii[i]`.
pub fn build_inset_rounded_polygon_svg_path(
    pts: &[CardPoint],
    edge_insets: &[f64],
    vertex_radii: &[f64],
) -> String {
    let m = pts.len();
    let mut signed_area2 = 0.0;
    for i in 0..m {
        let a = pts[i];
        let b = pts[(i + 1) % m];
        signed_area2 += a[0] * b[1] - b[0] * a[1];
    }
    let orient = if signed_area2 >= 0.0 { 1.0 } else { -1.0 };

    let mut line_origins = Vec::with_capacity(m);
    let mut line_dirs = Vec::with_capacity(m);
    for i in 0..m {
        let a = pts[i];
        let b = pts[(i + 1) % m];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        let len = if len == 0.0 { 1.0 } else { len };
        let ex = dx / len;
        let ey = dy / len;
        let nx = orient * -ey;
        let ny = orient * ex;
        let inset = edge_insets.get(i).copied().unwrap_or(0.0);
        line_origins.push([a[0] + inset * nx, a[1] + inset * ny]);
        line_dirs.push([ex, ey]);
    }

    let mut inset_verts = Vec::with_capacity(m);
    for i in 0..m {
        let prev_idx = (i + m - 1) % m;
        let q1 = line_origins[prev_idx];
        let d1 = line_dirs[prev_idx];
        let q2 = line_origins[i];
        let d2 = line_dirs[i];
        let cross = d1[0] * d2[1] - d1[1] * d2[0];
        if cross.abs() < 1e-7 {
            inset_verts.push(q2);
        } else {
            let rx = q2[0] - q1[0];
            let ry = q2[1] - q1[1];
            let t = (rx * d2[1] - ry * d2[0]) / cross;
            inset_verts.push([q1[0] + t * d1[0], q1[1] + t * d1[1]]);
        }
    }

    let mut parts: Vec<String> = Vec::with_capacity(m * 2 + 1);
    let len_eps = (pt_dist(inset_verts[0], inset_verts[1]) * 1e-4).max(1e-5);

    for i in 0..m {
        let prev = inset_verts[(i + m - 1) % m];
        let curr = inset_verts[i];
        let next = inset_verts[(i + 1) % m];
        let r_req = vertex_radii.get(i).copied().unwrap_or(0.0);

        let in_dx = curr[0] - prev[0];
        let in_dy = curr[1] - prev[1];
        let in_len = in_dx.hypot(in_dy);
        let out_dx = next[0] - curr[0];
        let out_dy = next[1] - curr[1];
        let out_len = out_dx.hypot(out_dy);

        let cmd = if i == 0 { "M" } else { "L" };
        if r_req <= 0.0 || in_len < len_eps || out_len < len_eps {
            parts.push(format!("{cmd} {} {}", fmt_num(curr[0]), fmt_num(curr[1])));
            continue;
        }

        let ux_in = in_dx / in_len;
        let uy_in = in_dy / in_len;
        let ux_out = out_dx / out_len;
        let uy_out = out_dy / out_len;
        let cos_interior = (-(ux_in * ux_out + uy_in * uy_out)).clamp(-0.999, 0.999);
        let half_theta = 0.5 * cos_interior.acos();
        let tan_half = half_theta.tan();

        if tan_half < 1e-3 {
            parts.push(format!("{cmd} {} {}", fmt_num(curr[0]), fmt_num(curr[1])));
            continue;
        }

        let max_setback = 0.42 * in_len.min(out_len);
        let setback = (r_req / tan_half).min(max_setback);
        let r_eff = setback * tan_half;
        let p_enter = [curr[0] - setback * ux_in, curr[1] - setback * uy_in];
        let p_exit = [curr[0] + setback * ux_out, curr[1] + setback * uy_out];
        let turn_cross = ux_in * uy_out - uy_in * ux_out;
        let sweep_flag = u8::from(turn_cross >= 0.0);

        parts.push(format!(
            "{cmd} {} {}",
            fmt_num(p_enter[0]),
            fmt_num(p_enter[1])
        ));
        parts.push(format!(
            "A {} {} 0 0 {sweep_flag} {} {}",
            fmt_num(r_eff),
            fmt_num(r_eff),
            fmt_num(p_exit[0]),
            fmt_num(p_exit[1])
        ));
    }

    parts.push("Z".to_string());
    parts.join(" ")
}

fn sample_quad_bezier(
    p0: CardPoint,
    ctrl: CardPoint,
    p2: CardPoint,
    t_start: f64,
    t_end: f64,
    steps: usize,
) -> Vec<CardPoint> {
    let mut out = Vec::with_capacity(steps + 1);
    for s in 0..=steps {
        let t = t_start + ((t_end - t_start) * (s as f64)) / (steps as f64);
        let mt = 1.0 - t;
        out.push([
            mt * mt * p0[0] + 2.0 * mt * t * ctrl[0] + t * t * p2[0],
            mt * mt * p0[1] + 2.0 * mt * t * ctrl[1] + t * t * p2[1],
        ]);
    }
    out
}

pub fn build_power_shoulder_gusset_paths(
    hex_radius: f64,
    border_width: f64,
    inner_radius: f64,
    include_outer_rim_gusset: bool,
) -> Vec<String> {
    let r_shoulder = border_width * 0.78;
    let s32 = SQRT3 * 0.5;
    let rim_shift_in = inner_radius * (28.0 / CARD_DEFAULT_INNER_RADIUS);
    let tuck_overlap = border_width * (12.0 / 910.2358);
    let half_b = border_width * 0.5;
    let mut paths = Vec::with_capacity(if include_outer_rim_gusset { 4 } else { 2 });

    let make_concave_gusset =
        |cx: f64, cy: f64, u1x: f64, u1y: f64, u2x: f64, u2y: f64| -> String {
            let ax = cx + r_shoulder * u1x;
            let ay = cy + r_shoulder * u1y;
            let bx = cx + r_shoulder * u2x;
            let by = cy + r_shoulder * u2y;
            let sweep = u8::from(u1x * u2y - u1y * u2x < 0.0);
            let ox = cx - tuck_overlap * (u1x + u2x);
            let oy = cy - tuck_overlap * (u1y + u2y);
            format!(
                "M {} {} L {} {} A {} {} 0 0 {sweep} {} {} Z",
                fmt_num(ox),
                fmt_num(oy),
                fmt_num(ax),
                fmt_num(ay),
                fmt_num(r_shoulder),
                fmt_num(r_shoulder),
                fmt_num(bx),
                fmt_num(by)
            )
        };

    for side in [-1.0_f64, 1.0_f64] {
        let n_in_x = -side * 0.5;
        let n_in_y = -s32;
        let t_apex_x = -side * s32;
        let t_apex_y = 0.5;
        let px = side * 0.75 * hex_radius + rim_shift_in * n_in_x;
        let py = -0.433_012_7 * hex_radius + rim_shift_in * n_in_y;

        paths.push(make_concave_gusset(
            px + half_b * t_apex_x,
            py + half_b * t_apex_y,
            t_apex_x,
            t_apex_y,
            n_in_x,
            n_in_y,
        ));
        if include_outer_rim_gusset {
            paths.push(make_concave_gusset(
                px - half_b * t_apex_x,
                py - half_b * t_apex_y,
                -t_apex_x,
                -t_apex_y,
                n_in_x,
                n_in_y,
            ));
        }
    }

    paths
}

pub fn build_standalone_power_pentagon_svg_path(
    hex_radius: f64,
    top_corner_radius: f64,
    bottom_tip_corner_radius: f64,
    shoulder_corner_radius: f64,
) -> String {
    let pts = get_card_hex_points(hex_radius, false);
    let v0 = pts[0];
    let v1 = pts[1];
    let v2 = pts[2];
    let v5 = pts[5];
    let s_left = pt_mean2(v0, v5);
    let s_right = pt_mean2(v1, v2);
    let tip = [0.0, 0.0];
    build_inset_rounded_polygon_svg_path(
        &[v0, v1, s_right, tip, s_left],
        &[0.0, 0.0, 0.0, 0.0, 0.0],
        &[
            top_corner_radius,
            top_corner_radius,
            shoulder_corner_radius,
            bottom_tip_corner_radius,
            shoulder_corner_radius,
        ],
    )
}

/// Builds the micro-rounded (`scale = 1`, permanently locked per design rule) corridor SVG paths
/// for a single `tile` in sector `edge_idx` (`0..6`).
pub fn build_sector_corridor_paths(
    tile: TileType,
    edge_idx: usize,
    inner_radius: f64,
) -> Vec<String> {
    if tile == TileType::Wall {
        return Vec::new();
    }
    let origin = [0.0, 0.0];
    let origin_eps = inner_radius * 1e-5;
    let points = get_card_hex_points(inner_radius, false);
    let divider_width = inner_radius * CARD_CORRIDOR_STROKE_RATIO;
    let hex_to_point = inner_radius * INV_SQRT3 * 0.75;
    let hex_to_edge = hex_to_point * (SQRT3 * 0.5);
    let half_gap = divider_width * 0.5;
    let r_tile = inner_radius * 0.0074;
    let steps = 18usize;

    let get_width_pts = |p1: CardPoint, p2: CardPoint| -> [CardPoint; 2] {
        let tri_edge = pt_dist(p1, p2);
        [
            pt_travel(p1, p2, (hex_to_edge * CARD_PATH_BUFFER) / tri_edge),
            pt_travel(p2, p1, (hex_to_edge * CARD_PATH_BUFFER) / tri_edge),
        ]
    };

    let point = points[edge_idx % 6];
    let next_point = points[(edge_idx + 1) % 6];
    let triangle = [origin, point, next_point];
    let middle = pt_mean3(origin, point, next_point);
    let tri_edge = pt_dist(origin, point);
    let tri_half = tri_edge * 0.5;
    let tri_leg = pyth_leg(tri_half, tri_edge);
    let tri_mid_leg = pyth_leg(tri_half, pt_dist(origin, middle));

    if tile == TileType::Fork {
        let mut out = Vec::with_capacity(3);
        for [p1, p2] in [[origin, point], [point, next_point], [next_point, origin]] {
            let right_p1 = line_extend_by(p1, middle, tri_mid_leg);
            let right_p2 = line_extend_by(p2, middle, tri_mid_leg);
            let wp = get_width_pts(p1, p2);
            let c2 = pt_travel(p2, right_p2, (hex_to_point * CARD_PATH_BUFFER) / tri_leg);
            let c1 = pt_travel(p1, right_p1, (hex_to_point * CARD_PATH_BUFFER) / tri_leg);
            let is_spoke = is_origin_pt(p1, origin_eps) || is_origin_pt(p2, origin_eps);
            let poly_pts = [wp[0], wp[1], c2, middle, c1];
            let edge_insets = [
                if is_spoke { half_gap } else { 0.0 },
                0.0,
                half_gap,
                half_gap,
                0.0,
            ];
            let vert_radii = [
                if is_spoke { r_tile } else { 0.0 },
                if is_spoke { r_tile } else { 0.0 },
                r_tile,
                r_tile * 1.15,
                r_tile,
            ];
            out.push(build_inset_rounded_polygon_svg_path(
                &poly_pts,
                &edge_insets,
                &vert_radii,
            ));
        }
        return out;
    }

    let variant_idx = match tile {
        TileType::West => 1,
        TileType::East => 2,
        TileType::Loop | TileType::Wall | TileType::Fork => 0,
    };
    let p = triangle[variant_idx % 3];
    let pr = triangle[(variant_idx + 1) % 3];
    let pl = triangle[(variant_idx + 2) % 3];
    let wp_r = get_width_pts(p, pr);
    let wp_l = get_width_pts(p, pl);

    let edge_point = line_extend_by(p, middle, tri_mid_leg);
    let distance = pt_dist(p, wp_r[1]) / deg_to_rad(60.0).sin();
    let right_p1 = line_extend_by(pl, middle, tri_mid_leg);
    let right_p2 = line_extend_by(pr, middle, tri_mid_leg);

    let outer_r = pt_travel(pr, right_p2, (hex_to_point * CARD_PATH_BUFFER) / tri_leg);
    let ctrl_outer = pt_travel(p, edge_point, distance / tri_leg);
    let outer_l = pt_travel(pl, right_p1, (hex_to_point * CARD_PATH_BUFFER) / tri_leg);
    let inner_apex = pt_travel(p, edge_point, (hex_to_point * CARD_PATH_BUFFER) / tri_leg);

    let is_spoke_r = is_origin_pt(p, origin_eps) || is_origin_pt(pr, origin_eps);
    let is_spoke_l = is_origin_pt(p, origin_eps) || is_origin_pt(pl, origin_eps);

    let arc_r = sample_quad_bezier(outer_r, ctrl_outer, outer_l, 0.0, 0.5, steps);
    let mut pts_r = Vec::with_capacity(arc_r.len() + 3);
    pts_r.push(wp_r[0]);
    pts_r.push(wp_r[1]);
    pts_r.extend_from_slice(&arc_r);
    pts_r.push(inner_apex);
    let n_r = pts_r.len();
    let mut insets_r = vec![0.0; n_r];
    let mut radii_r = vec![0.0; n_r];
    insets_r[0] = if is_spoke_r { half_gap } else { 0.0 };
    insets_r[n_r - 2] = half_gap;
    radii_r[0] = if is_spoke_r { r_tile } else { 0.0 };
    radii_r[1] = if is_spoke_r { r_tile } else { 0.0 };
    radii_r[2] = r_tile * 0.6;
    radii_r[n_r - 2] = r_tile;
    radii_r[n_r - 1] = r_tile;
    let d_r = build_inset_rounded_polygon_svg_path(&pts_r, &insets_r, &radii_r);

    let arc_l = sample_quad_bezier(outer_r, ctrl_outer, outer_l, 0.5, 1.0, steps);
    let mut pts_l = Vec::with_capacity(arc_l.len() + 3);
    pts_l.push(inner_apex);
    pts_l.extend_from_slice(&arc_l);
    pts_l.push(wp_l[1]);
    pts_l.push(wp_l[0]);
    let n_l = pts_l.len();
    let mut insets_l = vec![0.0; n_l];
    let mut radii_l = vec![0.0; n_l];
    insets_l[0] = half_gap;
    insets_l[n_l - 2] = if is_spoke_l { half_gap } else { 0.0 };
    radii_l[0] = r_tile;
    radii_l[1] = r_tile;
    radii_l[n_l - 3] = r_tile * 0.6;
    radii_l[n_l - 2] = if is_spoke_l { r_tile } else { 0.0 };
    radii_l[n_l - 1] = if is_spoke_l { r_tile } else { 0.0 };
    let d_l = build_inset_rounded_polygon_svg_path(&pts_l, &insets_l, &radii_l);

    vec![d_r, d_l]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CardNLayoutMetrics {
    pub outer_radius: f64,
    pub inner_radius: f64,
    pub inner_corner_radius: f64,
    pub trim_corner_radius: f64,
    pub front_stroke_center_radius: f64,
    pub front_stroke_width: f64,
    pub front_corner_radius: f64,
    pub bleed_stroke_width: f64,
    pub bleed_corner_radius: f64,
    pub divider_stroke_width: f64,
    pub role_hex_radius: f64,
    pub role_hex_border_width: f64,
    pub role_hex_corner_radius: f64,
    pub role_font_size: f64,
    pub role_line_height: f64,
    pub role_baseline_shift: f64,
    pub power_title_font_size: f64,
    pub power_title_baseline_y: f64,
    pub power_blurb_font_size: f64,
    pub power_blurb_baseline_y: f64,
    pub power_glyph_cy: f64,
    pub power_glyph_scale: f64,
    pub corner_vertices: [CardPoint; 6],
    pub inner_mask_path: String,
    pub trim_outer_path: String,
    pub front_border_path: String,
    pub role_hex_path: String,
    pub power_pentagon_path: String,
    pub power_standalone_pentagon_path: String,
    pub power_shoulder_gusset_paths: Vec<String>,
    pub power_shoulder_inside_gusset_paths: Vec<String>,
}

/// Computes canonical micro-rounded (`microRoundScale = 1`) `Card_N` layout metrics.
pub fn compute_card_n_layout_metrics(outer_radius: f64, inner_radius: f64) -> CardNLayoutMetrics {
    let inner_corner_radius = inner_radius * CARD_INNER_CORNER_RATIO;
    let trim_corner_radius = inner_corner_radius + (outer_radius - inner_radius);
    let front_stroke_center_radius = (outer_radius * 29.0) / 30.0;
    let front_stroke_width = outer_radius * CARD_BORDER_RATIO * 0.875;
    let front_corner_radius = inner_corner_radius + front_stroke_width * 0.5;
    let bleed_stroke_width = outer_radius * CARD_BORDER_RATIO * 1.75;
    let bleed_corner_radius = inner_corner_radius + bleed_stroke_width * 0.5;
    let divider_stroke_width = inner_radius * CARD_CORRIDOR_STROKE_RATIO;

    let role_hex_radius = inner_radius * INV_SQRT3 * CARD_HEX_SIZE_RATIO;
    let role_hex_border_width = role_hex_radius * CARD_HEX_BORDER_RATIO;
    let role_hex_corner_radius = role_hex_border_width * 1.35;

    let role_font_size = role_hex_radius * 0.21875;
    let role_line_height = role_font_size * 1.125;
    let role_baseline_shift = role_font_size * 0.2;

    let power_title_font_size = role_hex_radius * 0.21875 * 0.71875;
    let power_title_baseline_y = -role_hex_radius * 0.635 + power_title_font_size * 0.35;
    let power_blurb_font_size = role_hex_radius * 0.21875 * 0.75 * 0.875;
    let power_blurb_baseline_y = -role_hex_radius * 0.475 + power_blurb_font_size * 0.22;
    let power_glyph_cy = -role_hex_radius * 0.235;
    let power_glyph_scale = role_hex_radius * 0.132;

    let corner_vertices = get_card_hex_points(inner_radius, false);
    let inner_mask_path = build_rounded_hex_svg_path(inner_radius, inner_corner_radius, false);
    let trim_outer_path = build_rounded_hex_svg_path(outer_radius, trim_corner_radius, false);
    let front_border_path =
        build_rounded_hex_svg_path(front_stroke_center_radius, front_corner_radius, false);
    let role_hex_path = build_rounded_hex_svg_path(role_hex_radius, role_hex_corner_radius, true);
    let power_pentagon_path =
        build_rounded_hex_svg_path(role_hex_radius, role_hex_corner_radius, false);
    let shoulder_corner_r = role_hex_border_width * 0.78;
    let power_standalone_pentagon_path = build_standalone_power_pentagon_svg_path(
        role_hex_radius,
        role_hex_corner_radius,
        inner_corner_radius,
        shoulder_corner_r,
    );
    let power_shoulder_gusset_paths = build_power_shoulder_gusset_paths(
        role_hex_radius,
        role_hex_border_width,
        inner_radius,
        true,
    );
    let power_shoulder_inside_gusset_paths = build_power_shoulder_gusset_paths(
        role_hex_radius,
        role_hex_border_width,
        inner_radius,
        false,
    );

    CardNLayoutMetrics {
        outer_radius,
        inner_radius,
        inner_corner_radius,
        trim_corner_radius,
        front_stroke_center_radius,
        front_stroke_width,
        front_corner_radius,
        bleed_stroke_width,
        bleed_corner_radius,
        divider_stroke_width,
        role_hex_radius,
        role_hex_border_width,
        role_hex_corner_radius,
        role_font_size,
        role_line_height,
        role_baseline_shift,
        power_title_font_size,
        power_title_baseline_y,
        power_blurb_font_size,
        power_blurb_baseline_y,
        power_glyph_cy,
        power_glyph_scale,
        corner_vertices,
        inner_mask_path,
        trim_outer_path,
        front_border_path,
        role_hex_path,
        power_pentagon_path,
        power_standalone_pentagon_path,
        power_shoulder_gusset_paths,
        power_shoulder_inside_gusset_paths,
    }
}

/// Complete precomputed static `Card_N` geometry emitted by `lablife-codegen` into
/// `@lablife/contract/src/generated/cardGeometry.json`, eliminating runtime SVG geometry math in TS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StaticCardGeometry {
    pub standard: CardNLayoutMetrics,
    pub print: CardNLayoutMetrics,
    /// Precomputed corridor fill paths keyed by tile type (`"wall"`, `"fork"`, `"loop"`, `"west"`,
    /// `"east"`) -> 6 local sectors (`0..6`) at standard interactive `CARD_INNER_R`.
    pub standard_sector_corridors: BTreeMap<String, [Vec<String>; 6]>,
}

pub fn build_static_card_geometry() -> StaticCardGeometry {
    let standard = compute_card_n_layout_metrics(CARD_OUTER_R, CARD_INNER_R);
    let print = compute_card_n_layout_metrics(CARD_DEFAULT_OUTER_RADIUS, CARD_DEFAULT_INNER_RADIUS);

    let mut standard_sector_corridors: BTreeMap<String, [Vec<String>; 6]> = BTreeMap::new();
    for (name, tile) in [
        ("wall", TileType::Wall),
        ("fork", TileType::Fork),
        ("loop", TileType::Loop),
        ("west", TileType::West),
        ("east", TileType::East),
    ] {
        let sectors: [Vec<String>; 6] = core::array::from_fn(|edge_idx| {
            build_sector_corridor_paths(tile, edge_idx, CARD_INNER_R)
        });
        standard_sector_corridors.insert(name.to_string(), sectors);
    }

    StaticCardGeometry {
        standard,
        print,
        standard_sector_corridors,
    }
}
