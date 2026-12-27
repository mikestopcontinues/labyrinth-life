//! Elongated-hex center logo cutout geometry and Liang-Barsky convex clip in lattice units
//! `u = inner_radius / 24`.

const SQRT3: f64 = 1.732_050_807_568_877_2;
const CUTOUT_TOLERANCE: f64 = 1e-6;

/// Half-height of the 50% x 12.5% elongated-hex cutout in lattice units `u`.
pub const MAZE_LOGO_CUTOUT_HALF_H: f64 = 1.5 * SQRT3;

/// Half-width of the elongated-hex cutout in lattice units `u`.
pub const MAZE_LOGO_CUTOUT_HALF_W: f64 = 12.0;

/// Six outward-facing half-planes defining the unrotated elongated hex cutout:
/// `nx * x + ny * y <= d`.
const CUTOUT_HALF_PLANES: [[f64; 3]; 6] = [
    [0.0, 1.0, MAZE_LOGO_CUTOUT_HALF_H],
    [0.0, -1.0, MAZE_LOGO_CUTOUT_HALF_H],
    [SQRT3 * 0.5, 0.5, 6.0 * SQRT3],
    [SQRT3 * 0.5, -0.5, 6.0 * SQRT3],
    [-SQRT3 * 0.5, 0.5, 6.0 * SQRT3],
    [-SQRT3 * 0.5, -0.5, 6.0 * SQRT3],
];

fn inverse_rotate_point([x, y]: [f64; 2], rot_deg: f64) -> [f64; 2] {
    if rot_deg.abs() < 1e-9 {
        return [x, y];
    }
    let (sin_r, cos_r) = rot_deg.to_radians().sin_cos();
    [x * cos_r + y * sin_r, -x * sin_r + y * cos_r]
}

/// Returns `true` if `(x, y)` (in lattice units `u`) lies inside or on the boundary
/// of the rotated elongated-hex logo cutout.
#[must_use]
pub fn is_point_in_logo_cutout(pt: [f64; 2], rot_deg: f64) -> bool {
    let [lx, ly] = inverse_rotate_point(pt, rot_deg);
    for [nx, ny, d] in CUTOUT_HALF_PLANES {
        if nx * lx + ny * ly > d + CUTOUT_TOLERANCE {
            return false;
        }
    }
    true
}

/// Returns `true` if a lattice edge segment `p1 -> p2` touches or crosses the closed
/// rotated elongated-hex logo cutout (Liang-Barsky convex clip).
#[must_use]
pub fn does_segment_intersect_logo_cutout(p1: [f64; 2], p2: [f64; 2], rot_deg: f64) -> bool {
    if is_point_in_logo_cutout(p1, rot_deg) || is_point_in_logo_cutout(p2, rot_deg) {
        return true;
    }
    let [x1, y1] = inverse_rotate_point(p1, rot_deg);
    let [x2, y2] = inverse_rotate_point(p2, rot_deg);
    let dx = x2 - x1;
    let dy = y2 - y1;

    let mut t_min = 0.0_f64;
    let mut t_max = 1.0_f64;

    for [nx, ny, d] in CUTOUT_HALF_PLANES {
        let num = d + CUTOUT_TOLERANCE - (nx * x1 + ny * y1);
        let den = nx * dx + ny * dy;
        if den.abs() <= 1e-12 {
            if num < 0.0 {
                return false;
            }
            continue;
        }
        let t = num / den;
        if den > 0.0 {
            t_max = t_max.min(t);
        } else {
            t_min = t_min.max(t);
        }
        if t_min > t_max {
            return false;
        }
    }
    t_min <= t_max
}
