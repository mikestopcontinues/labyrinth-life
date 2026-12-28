//! Spec-compliant SVG `d` path parser, uniform path transformer, and W3C F.6.5/F.6.6
//! elliptical arc / cubic / quadratic Bezier polyline flattener.

use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedSvgSegment {
    pub cmd: char,
    pub args: Vec<f64>,
}

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

fn arg_arity(cmd: char) -> Option<usize> {
    match cmd {
        'M' | 'm' | 'L' | 'l' | 'T' | 't' => Some(2),
        'H' | 'h' | 'V' | 'v' => Some(1),
        'C' | 'c' => Some(6),
        'S' | 's' | 'Q' | 'q' => Some(4),
        'A' | 'a' => Some(7),
        'Z' | 'z' => Some(0),
        _ => None,
    }
}

fn skip_sep(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | b',') {
        i += 1;
    }
    i
}

fn read_number(src: &str, start: usize) -> Option<(f64, usize)> {
    let bytes = src.as_bytes();
    let i = skip_sep(bytes, start);
    if i >= bytes.len() {
        return None;
    }
    let mut j = i;
    if matches!(bytes[j], b'+' | b'-') {
        j += 1;
    }
    let mut has_digit = false;
    while j < bytes.len() && bytes[j].is_ascii_digit() {
        has_digit = true;
        j += 1;
    }
    if j < bytes.len() && bytes[j] == b'.' {
        j += 1;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            has_digit = true;
            j += 1;
        }
    }
    if !has_digit {
        return None;
    }
    if j < bytes.len() && matches!(bytes[j], b'e' | b'E') {
        let save = j;
        j += 1;
        if j < bytes.len() && matches!(bytes[j], b'+' | b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == exp_start {
            j = save;
        }
    }
    let val = src[i..j].parse::<f64>().ok()?;
    val.is_finite().then_some((val, j))
}

fn read_flag(src: &str, start: usize) -> Option<(f64, usize)> {
    let bytes = src.as_bytes();
    let i = skip_sep(bytes, start);
    match bytes.get(i) {
        Some(b'0') => Some((0.0, i + 1)),
        Some(b'1') => Some((1.0, i + 1)),
        _ => None,
    }
}

/// Spec-compliant SVG `d` parser supporting compact signs (`0.5-0.3`) and compact elliptical
/// arc flags (`A 0.4 0.4 0 10 0.2 0.2`). Returns `None` if malformed.
#[must_use]
pub fn parse_svg_path_segments(d: &str) -> Option<Vec<ParsedSvgSegment>> {
    let bytes = d.as_bytes();
    let mut i = 0usize;
    let mut active_cmd: Option<char> = None;
    let mut segments = Vec::new();

    loop {
        i = skip_sep(bytes, i);
        if i >= bytes.len() {
            break;
        }
        let ch = bytes[i] as char;
        let cmd = if arg_arity(ch).is_some() {
            i += 1;
            active_cmd = Some(ch);
            ch
        } else {
            let prev = active_cmd?;
            match prev {
                'M' => 'L',
                'm' => 'l',
                'Z' | 'z' => return None,
                other => other,
            }
        };

        let arity = arg_arity(cmd)?;
        if arity == 0 {
            segments.push(ParsedSvgSegment {
                cmd,
                args: Vec::new(),
            });
            continue;
        }

        let mut args = Vec::with_capacity(arity);
        if matches!(cmd, 'A' | 'a') {
            let (rx, n1) = read_number(d, i)?;
            let (ry, n2) = read_number(d, n1)?;
            let (rot, n3) = read_number(d, n2)?;
            let (large, n4) = read_flag(d, n3)?;
            let (sweep, n5) = read_flag(d, n4)?;
            let (x, n6) = read_number(d, n5)?;
            let (y, n7) = read_number(d, n6)?;
            args.extend([rx, ry, rot, large, sweep, x, y]);
            i = n7;
        } else {
            for _ in 0..arity {
                let (v, next) = read_number(d, i)?;
                args.push(v);
                i = next;
            }
        }
        segments.push(ParsedSvgSegment { cmd, args });
    }
    Some(segments)
}

/// Applies uniform scaling `scale` and translation `(dx, dy)` to an SVG path string.
#[must_use]
pub fn transform_svg_path_uniform(d: &str, scale: f64, dx: f64, dy: f64) -> Option<String> {
    let segs = parse_svg_path_segments(d)?;
    let mut out = String::new();
    for (idx, seg) in segs.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        out.push(seg.cmd);
        // Per SVG Path spec, the first coordinate pair of an initial lowercase `m` at index 0
        // is absolute (subsequent pairs are already split into relative `l` segments).
        let is_rel = seg.cmd.is_ascii_lowercase() && !(idx == 0 && seg.cmd == 'm');
        let tx = |x: f64| if is_rel { x * scale } else { x * scale + dx };
        let ty = |y: f64| if is_rel { y * scale } else { y * scale + dy };
        let fmt = |v: f64| round4(v);
        match seg.cmd {
            'Z' | 'z' => {}
            'H' | 'h' => {
                let _ = write!(out, " {}", fmt(tx(seg.args[0])));
            }
            'V' | 'v' => {
                let _ = write!(out, " {}", fmt(ty(seg.args[0])));
            }
            'A' | 'a' => {
                let _ = write!(
                    out,
                    " {} {} {} {} {} {} {}",
                    fmt(seg.args[0] * scale),
                    fmt(seg.args[1] * scale),
                    fmt(seg.args[2]),
                    seg.args[3] as i32,
                    seg.args[4] as i32,
                    fmt(tx(seg.args[5])),
                    fmt(ty(seg.args[6])),
                );
            }
            _ => {
                for pair in seg.args.as_chunks::<2>().0 {
                    let _ = write!(out, " {} {}", fmt(tx(pair[0])), fmt(ty(pair[1])));
                }
            }
        }
    }
    Some(out)
}

#[allow(clippy::too_many_arguments)]
fn sample_svg_arc(
    x1: f64,
    y1: f64,
    mut rx: f64,
    mut ry: f64,
    phi_deg: f64,
    large_arc: bool,
    sweep: bool,
    x2: f64,
    y2: f64,
    out: &mut Vec<[f64; 2]>,
) {
    rx = rx.abs();
    ry = ry.abs();
    if rx < 1e-6 || ry < 1e-6 || ((x1 - x2).abs() < 1e-7 && (y1 - y2).abs() < 1e-7) {
        out.push([x2, y2]);
        return;
    }
    let phi = phi_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx2 = (x1 - x2) * 0.5;
    let dy2 = (y1 - y2) * 0.5;
    let x1p = cos_p * dx2 + sin_p * dy2;
    let y1p = -sin_p * dx2 + cos_p * dy2;

    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
    let den = (rx2 * y1p2 + ry2 * x1p2).max(1e-12);
    let sign = if large_arc == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).sqrt();
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * -(ry * x1p / rx);
    let cx = cos_p * cxp - sin_p * cyp + f64::midpoint(x1, x2);
    let cy = sin_p * cxp + cos_p * cyp + f64::midpoint(y1, y2);

    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| -> f64 {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let cos_a = (dot / len.max(1e-12)).clamp(-1.0, 1.0);
        let a = cos_a.acos();
        if ux * vy - uy * vx < 0.0 { -a } else { a }
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut dtheta = angle(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= 2.0 * PI;
    } else if sweep && dtheta < 0.0 {
        dtheta += 2.0 * PI;
    }
    let steps = ((dtheta.abs() / (PI / 10.0)).ceil() as usize).clamp(4, 24);
    for s in 1..=steps {
        let t = theta1 + dtheta * (s as f64 / steps as f64);
        let (st, ct) = t.sin_cos();
        let px = cos_p * rx * ct - sin_p * ry * st + cx;
        let py = sin_p * rx * ct + cos_p * ry * st + cy;
        out.push([px, py]);
    }
}

#[derive(Debug, Clone, Copy)]
enum SvgOp {
    Move,
    Line,
    HLine,
    VLine,
    Cubic,
    SmoothCubic,
    Quad,
    SmoothQuad,
    Arc,
    Close,
}

fn parse_svg_op(cmd: char) -> Option<(SvgOp, bool)> {
    let op = match cmd {
        'M' | 'm' => SvgOp::Move,
        'L' | 'l' => SvgOp::Line,
        'H' | 'h' => SvgOp::HLine,
        'V' | 'v' => SvgOp::VLine,
        'C' | 'c' => SvgOp::Cubic,
        'S' | 's' => SvgOp::SmoothCubic,
        'Q' | 'q' => SvgOp::Quad,
        'T' | 't' => SvgOp::SmoothQuad,
        'A' | 'a' => SvgOp::Arc,
        'Z' | 'z' => SvgOp::Close,
        _ => return None,
    };
    Some((op, cmd.is_ascii_lowercase()))
}

fn sample_cubic_bezier(
    p0: [f64; 2],
    p1: [f64; 2],
    p2: [f64; 2],
    p3: [f64; 2],
    out: &mut Vec<[f64; 2]>,
) {
    for s in 1..=8 {
        let t = f64::from(s) / 8.0;
        let mt = 1.0 - t;
        let px = mt.powi(3) * p0[0]
            + 3.0 * mt * mt * t * p1[0]
            + 3.0 * mt * t * t * p2[0]
            + t.powi(3) * p3[0];
        let py = mt.powi(3) * p0[1]
            + 3.0 * mt * mt * t * p1[1]
            + 3.0 * mt * t * t * p2[1]
            + t.powi(3) * p3[1];
        out.push([px, py]);
    }
}

fn sample_quad_bezier(
    cx: f64,
    cy: f64,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    out: &mut Vec<[f64; 2]>,
) {
    for s in 1..=8 {
        let t = f64::from(s) / 8.0;
        let mt = 1.0 - t;
        let px = mt * mt * cx + 2.0 * mt * t * x1 + t * t * x2;
        let py = mt * mt * cy + 2.0 * mt * t * y1 + t * t * y2;
        out.push([px, py]);
    }
}

pub(crate) fn flatten_svg_subpaths(d: &str) -> Vec<Vec<[f64; 2]>> {
    let Some(segs) = parse_svg_path_segments(d) else {
        return Vec::new();
    };
    let mut paths: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut cur = Vec::new();
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut sx, mut sy) = (0.0, 0.0);
    let mut last_cubic_ctrl: Option<[f64; 2]> = None;
    let mut last_quad_ctrl: Option<[f64; 2]> = None;

    for seg in segs {
        let Some((op, rel)) = parse_svg_op(seg.cmd) else {
            continue;
        };
        let ox = if rel { cx } else { 0.0 };
        let oy = if rel { cy } else { 0.0 };
        match op {
            SvgOp::Move => {
                if cur.len() >= 3 {
                    paths.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
                cx = ox + seg.args[0];
                cy = oy + seg.args[1];
                sx = cx;
                sy = cy;
                cur.push([cx, cy]);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            SvgOp::Line => {
                cx = ox + seg.args[0];
                cy = oy + seg.args[1];
                cur.push([cx, cy]);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            SvgOp::HLine => {
                cx = ox + seg.args[0];
                cur.push([cx, cy]);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            SvgOp::VLine => {
                cy = oy + seg.args[0];
                cur.push([cx, cy]);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            SvgOp::Cubic => {
                let (x1, y1) = (ox + seg.args[0], oy + seg.args[1]);
                let (x2, y2) = (ox + seg.args[2], oy + seg.args[3]);
                let (x3, y3) = (ox + seg.args[4], oy + seg.args[5]);
                sample_cubic_bezier([cx, cy], [x1, y1], [x2, y2], [x3, y3], &mut cur);
                cx = x3;
                cy = y3;
                last_cubic_ctrl = Some([x2, y2]);
                last_quad_ctrl = None;
            }
            SvgOp::SmoothCubic => {
                let (x1, y1) = match last_cubic_ctrl {
                    Some([px, py]) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                let (x2, y2) = (ox + seg.args[0], oy + seg.args[1]);
                let (x3, y3) = (ox + seg.args[2], oy + seg.args[3]);
                sample_cubic_bezier([cx, cy], [x1, y1], [x2, y2], [x3, y3], &mut cur);
                cx = x3;
                cy = y3;
                last_cubic_ctrl = Some([x2, y2]);
                last_quad_ctrl = None;
            }
            SvgOp::Quad => {
                let (x1, y1) = (ox + seg.args[0], oy + seg.args[1]);
                let (x2, y2) = (ox + seg.args[2], oy + seg.args[3]);
                sample_quad_bezier(cx, cy, x1, y1, x2, y2, &mut cur);
                cx = x2;
                cy = y2;
                last_quad_ctrl = Some([x1, y1]);
                last_cubic_ctrl = None;
            }
            SvgOp::SmoothQuad => {
                let (x1, y1) = match last_quad_ctrl {
                    Some([px, py]) => (2.0 * cx - px, 2.0 * cy - py),
                    None => (cx, cy),
                };
                let (x2, y2) = (ox + seg.args[0], oy + seg.args[1]);
                sample_quad_bezier(cx, cy, x1, y1, x2, y2, &mut cur);
                cx = x2;
                cy = y2;
                last_quad_ctrl = Some([x1, y1]);
                last_cubic_ctrl = None;
            }
            SvgOp::Arc => {
                let nx = ox + seg.args[5];
                let ny = oy + seg.args[6];
                sample_svg_arc(
                    cx,
                    cy,
                    seg.args[0],
                    seg.args[1],
                    seg.args[2],
                    seg.args[3] > 0.5,
                    seg.args[4] > 0.5,
                    nx,
                    ny,
                    &mut cur,
                );
                cx = nx;
                cy = ny;
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            SvgOp::Close => {
                cx = sx;
                cy = sy;
                if cur.len() >= 3 {
                    paths.push(std::mem::take(&mut cur));
                } else {
                    cur.clear();
                }
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
        }
    }
    if cur.len() >= 3 {
        paths.push(cur);
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_paths_close(a: &[Vec<[f64; 2]>], b: &[Vec<[f64; 2]>]) {
        assert_eq!(a.len(), b.len());
        assert_ne!(a.len(), 0);
        for (pa, pb) in a.iter().zip(b.iter()) {
            assert_eq!(pa.len(), pb.len());
            for (pt_a, pt_b) in pa.iter().zip(pb.iter()) {
                assert!(
                    (pt_a[0] - pt_b[0]).abs() < 1e-9 && (pt_a[1] - pt_b[1]).abs() < 1e-9,
                    "point mismatch: {pt_a:?} vs {pt_b:?}"
                );
            }
        }
    }

    #[test]
    fn smooth_cubic_and_quadratic_beziers_match_explicit_curves() {
        // Absolute S following C reflects (0.2, 0.8) across (0.5, 0.5) -> (0.8, 0.2)
        let smooth_c = flatten_svg_subpaths("M 0 0 C 0.1 0.6 0.2 0.8 0.5 0.5 S 0.9 0.4 1.0 0.0 Z");
        let explicit_c =
            flatten_svg_subpaths("M 0 0 C 0.1 0.6 0.2 0.8 0.5 0.5 C 0.8 0.2 0.9 0.4 1.0 0.0 Z");
        assert_paths_close(&smooth_c, &explicit_c);

        // Relative s following c
        let smooth_rel_c =
            flatten_svg_subpaths("M 0 0 c 0.1 0.6 0.2 0.8 0.5 0.5 s 0.4 -0.1 0.5 -0.5 Z");
        assert_paths_close(&smooth_rel_c, &explicit_c);

        // Absolute T following Q reflects (0.25, 0.75) across (0.5, 0.5) -> (0.75, 0.25)
        let smooth_q = flatten_svg_subpaths("M 0 0 Q 0.25 0.75 0.5 0.5 T 1.0 0.0 Z");
        let explicit_q = flatten_svg_subpaths("M 0 0 Q 0.25 0.75 0.5 0.5 Q 0.75 0.25 1.0 0.0 Z");
        assert_paths_close(&smooth_q, &explicit_q);

        // Relative t following q
        let smooth_rel_q = flatten_svg_subpaths("M 0 0 q 0.25 0.75 0.5 0.5 t 0.5 -0.5 Z");
        assert_paths_close(&smooth_rel_q, &explicit_q);

        // S/T without preceding cubic/quad defaults reflected control point to current point
        let standalone_s = flatten_svg_subpaths("M 0 0 S 0.5 1.0 1.0 0.0 Z");
        let explicit_s0 = flatten_svg_subpaths("M 0 0 C 0 0 0.5 1.0 1.0 0.0 Z");
        assert_paths_close(&standalone_s, &explicit_s0);

        let standalone_t = flatten_svg_subpaths("M 0 0 T 1.0 0.5 L 0 1 Z");
        let explicit_t0 = flatten_svg_subpaths("M 0 0 Q 0 0 1.0 0.5 L 0 1 Z");
        assert_paths_close(&standalone_t, &explicit_t0);
    }
}
