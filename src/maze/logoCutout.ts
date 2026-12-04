// types

export type CutoutPoint = readonly [number, number];

// vars

const SQRT3 = Math.sqrt(3);
const CUTOUT_TOLERANCE = 1e-6;

/** Half-height of the 50% × 12.5% elongated-hex cutout in lattice units u = innerRadius / 24. */
export const MAZE_LOGO_CUTOUT_HALF_H = 1.5 * SQRT3; // 2.598076211353316u

/** Half-width of the elongated-hex cutout in lattice units u. */
export const MAZE_LOGO_CUTOUT_HALF_W = 12;

/**
 * Six outward-facing half-planes defining the unrotated elongated hex cutout:
 * vertices (-12, 0), (-10.5, -1.5√3), (10.5, -1.5√3), (12, 0), (10.5, 1.5√3), (-10.5, 1.5√3).
 * Every plane is expressed as nx * x + ny * y <= d with unit outward normal (nx, ny).
 */
const CUTOUT_HALF_PLANES: ReadonlyArray<readonly [number, number, number]> = [
  [0, 1, MAZE_LOGO_CUTOUT_HALF_H],
  [0, -1, MAZE_LOGO_CUTOUT_HALF_H],
  [SQRT3 / 2, 0.5, 6 * SQRT3],
  [SQRT3 / 2, -0.5, 6 * SQRT3],
  [-SQRT3 / 2, 0.5, 6 * SQRT3],
  [-SQRT3 / 2, -0.5, 6 * SQRT3],
];

// fns

const inverseRotatePoint = ([x, y]: CutoutPoint, rotDeg: number): CutoutPoint => {
  if (rotDeg === 0) return [x, y];
  const rad = (rotDeg * Math.PI) / 180;
  const cos = Math.cos(rad);
  const sin = Math.sin(rad);
  return [x * cos + y * sin, -x * sin + y * cos];
};

/**
 * Returns true if point `(x, y)` (in lattice units u) lies inside or on the boundary
 * of the rotated elongated-hex logo cutout (within `tolerance`, default 1e-6u).
 */
export const isPointInLogoCutout = (
  pt: CutoutPoint,
  rotDeg: number,
  tolerance = CUTOUT_TOLERANCE,
): boolean => {
  const [lx, ly] = inverseRotatePoint(pt, rotDeg);
  for (const [nx, ny, d] of CUTOUT_HALF_PLANES) {
    if (nx * lx + ny * ly > d + tolerance) {
      return false;
    }
  }
  return true;
};

/**
 * Returns true if a lattice edge segment `p1 -> p2` (in lattice units u) touches or
 * crosses the closed rotated elongated-hex logo cutout (Liang-Barsky convex clip).
 */
export const doesSegmentIntersectLogoCutout = (
  p1: CutoutPoint,
  p2: CutoutPoint,
  rotDeg: number,
  tolerance = CUTOUT_TOLERANCE,
): boolean => {
  if (isPointInLogoCutout(p1, rotDeg, tolerance) || isPointInLogoCutout(p2, rotDeg, tolerance)) {
    return true;
  }

  const [x1, y1] = inverseRotatePoint(p1, rotDeg);
  const [x2, y2] = inverseRotatePoint(p2, rotDeg);
  const dx = x2 - x1;
  const dy = y2 - y1;

  let tMin = 0;
  let tMax = 1;

  for (const [nx, ny, d] of CUTOUT_HALF_PLANES) {
    const num = d + tolerance - (nx * x1 + ny * y1);
    const den = nx * dx + ny * dy;
    if (Math.abs(den) <= 1e-12) {
      if (num < 0) return false;
      continue;
    }
    const t = num / den;
    if (den > 0) {
      if (t < tMax) tMax = t;
    } else if (t > tMin) {
      tMin = t;
    }
    if (tMin > tMax) return false;
  }

  return tMin <= tMax;
};
