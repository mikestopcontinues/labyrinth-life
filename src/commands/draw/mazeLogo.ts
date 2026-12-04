// import

import { Circle, Path, type G } from '@svgdotjs/svg.js';
import chroma from 'chroma-js';
import type { CardColorSelect, MazeChipSelect } from 'db';
import type { MazeChipLoop } from 'model/packCardData';
import type { Point } from './geometry';
import { createGroup, type DrawCardOpts } from './drawBaseCard';
import { getFill } from './svgStyles';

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

/**
 * Static outlined glyph paths for "labyrinth life" (Avenir Medium, lowercase, i-tittles removed)
 * in lattice units u = innerRadius / 24 about card centre, taken verbatim from
 * labyrinth-life-logo-reference.svg (asset 1f37c310d0563596318961e648f3a589).
 */
const WORDMARK_LABYRINTH_D =
  'M0.278 -2.797L0.611 -2.797L0.611 0L0.278 0ZM1.147 -1.539Q1.288 -1.669 1.473 -1.734Q1.658 -1.798 1.843 -1.798Q2.035 -1.798 2.174 -1.75Q2.313 -1.702 2.402 -1.621Q2.49 -1.539 2.533 -1.434Q2.575 -1.328 2.575 -1.214L2.575 -0.318Q2.575 -0.226 2.579 -0.148Q2.583 -0.07 2.59 0L2.294 0Q2.283 -0.133 2.283 -0.266L2.276 -0.266Q2.165 -0.096 2.013 -0.026Q1.861 0.044 1.661 0.044Q1.539 0.044 1.428 0.011Q1.317 -0.022 1.234 -0.089Q1.151 -0.155 1.103 -0.253Q1.055 -0.352 1.055 -0.481Q1.055 -0.651 1.13 -0.766Q1.206 -0.881 1.338 -0.953Q1.469 -1.025 1.645 -1.056Q1.821 -1.088 2.02 -1.088L2.265 -1.088L2.265 -1.162Q2.265 -1.229 2.239 -1.295Q2.213 -1.362 2.161 -1.415Q2.109 -1.469 2.031 -1.5Q1.954 -1.532 1.846 -1.532Q1.75 -1.532 1.678 -1.513Q1.606 -1.495 1.547 -1.467Q1.488 -1.439 1.439 -1.402Q1.391 -1.365 1.347 -1.332ZM2.087 -0.844Q1.969 -0.844 1.845 -0.831Q1.721 -0.818 1.619 -0.781Q1.517 -0.744 1.452 -0.677Q1.388 -0.611 1.388 -0.507Q1.388 -0.355 1.489 -0.289Q1.591 -0.222 1.765 -0.222Q1.902 -0.222 1.998 -0.268Q2.094 -0.315 2.154 -0.389Q2.213 -0.463 2.239 -0.553Q2.265 -0.644 2.265 -0.733L2.265 -0.844ZM3.06 -2.797L3.393 -2.797L3.393 -1.502L3.401 -1.502Q3.489 -1.639 3.656 -1.719Q3.822 -1.798 4.011 -1.798Q4.215 -1.798 4.379 -1.728Q4.544 -1.658 4.661 -1.534Q4.777 -1.41 4.84 -1.241Q4.903 -1.073 4.903 -0.877Q4.903 -0.681 4.84 -0.514Q4.777 -0.348 4.661 -0.222Q4.544 -0.096 4.379 -0.026Q4.215 0.044 4.011 0.044Q3.834 0.044 3.665 -0.033Q3.497 -0.111 3.401 -0.252L3.393 -0.252L3.393 0L3.06 0ZM3.97 -0.266Q4.104 -0.266 4.211 -0.313Q4.318 -0.359 4.392 -0.438Q4.466 -0.518 4.507 -0.631Q4.548 -0.744 4.548 -0.877Q4.548 -1.01 4.507 -1.123Q4.466 -1.236 4.392 -1.315Q4.318 -1.395 4.211 -1.441Q4.104 -1.488 3.97 -1.488Q3.837 -1.488 3.73 -1.441Q3.623 -1.395 3.549 -1.315Q3.475 -1.236 3.434 -1.123Q3.393 -1.01 3.393 -0.877Q3.393 -0.744 3.434 -0.631Q3.475 -0.518 3.549 -0.438Q3.623 -0.359 3.73 -0.313Q3.837 -0.266 3.97 -0.266ZM5.11 -1.754L5.495 -1.754L6.017 -0.385L6.024 -0.385L6.52 -1.754L6.879 -1.754L6.046 0.377Q6.002 0.492 5.954 0.587Q5.906 0.681 5.839 0.747Q5.773 0.814 5.678 0.851Q5.584 0.888 5.447 0.888Q5.373 0.888 5.297 0.879Q5.221 0.87 5.151 0.84L5.192 0.537Q5.291 0.577 5.391 0.577Q5.469 0.577 5.523 0.557Q5.576 0.537 5.615 0.498Q5.654 0.459 5.68 0.407Q5.706 0.355 5.732 0.289L5.839 0.011ZM7.171 -1.754L7.504 -1.754L7.504 -1.484L7.512 -1.484Q7.545 -1.554 7.6 -1.611Q7.656 -1.669 7.724 -1.71Q7.793 -1.75 7.874 -1.774Q7.956 -1.798 8.037 -1.798Q8.119 -1.798 8.185 -1.776L8.17 -1.417Q8.13 -1.428 8.089 -1.436Q8.048 -1.443 8.007 -1.443Q7.763 -1.443 7.634 -1.306Q7.504 -1.169 7.504 -0.881L7.504 0L7.171 0ZM8.64 -1.754L8.973 -1.754L8.973 0L8.64 0ZM9.576 -1.754L9.909 -1.754L9.909 -1.484L9.917 -1.484Q9.98 -1.624 10.135 -1.711Q10.291 -1.798 10.494 -1.798Q10.62 -1.798 10.736 -1.76Q10.853 -1.721 10.94 -1.639Q11.027 -1.558 11.079 -1.43Q11.131 -1.303 11.131 -1.129L11.131 0L10.798 0L10.798 -1.036Q10.798 -1.158 10.764 -1.245Q10.731 -1.332 10.675 -1.386Q10.62 -1.439 10.548 -1.463Q10.476 -1.488 10.398 -1.488Q10.294 -1.488 10.205 -1.454Q10.117 -1.421 10.05 -1.349Q9.983 -1.277 9.946 -1.166Q9.909 -1.055 9.909 -0.903L9.909 0L9.576 0ZM12.574 -1.465L12.096 -1.465L12.096 -0.67Q12.096 -0.596 12.1 -0.524Q12.104 -0.451 12.128 -0.394Q12.152 -0.337 12.202 -0.302Q12.252 -0.266 12.348 -0.266Q12.407 -0.266 12.47 -0.278Q12.533 -0.289 12.585 -0.318L12.585 -0.015Q12.526 0.019 12.431 0.031Q12.337 0.044 12.285 0.044Q12.093 0.044 11.987 -0.009Q11.882 -0.063 11.832 -0.148Q11.782 -0.233 11.773 -0.339Q11.763 -0.444 11.763 -0.551L11.763 -1.465L11.378 -1.465L11.378 -1.754L11.763 -1.754L11.763 -2.246L12.096 -2.246L12.096 -1.754L12.574 -1.754ZM13.003 -2.797L13.336 -2.797L13.336 -1.484L13.343 -1.484Q13.406 -1.624 13.562 -1.711Q13.717 -1.798 13.921 -1.798Q14.046 -1.798 14.163 -1.76Q14.28 -1.721 14.366 -1.639Q14.453 -1.558 14.505 -1.43Q14.557 -1.303 14.557 -1.129L14.557 0L14.224 0L14.224 -1.036Q14.224 -1.158 14.191 -1.245Q14.157 -1.332 14.102 -1.386Q14.046 -1.439 13.974 -1.463Q13.902 -1.488 13.824 -1.488Q13.721 -1.488 13.632 -1.454Q13.543 -1.421 13.477 -1.349Q13.41 -1.277 13.373 -1.166Q13.336 -1.055 13.336 -0.903L13.336 0L13.003 0Z';

const WORDMARK_LIFE_D =
  'M0.278 -2.797L0.611 -2.797L0.611 0L0.278 0ZM1.24 -1.754L1.573 -1.754L1.573 0L1.24 0ZM2.305 -1.465L1.928 -1.465L1.928 -1.754L2.305 -1.754L2.305 -2.146Q2.305 -2.498 2.44 -2.67Q2.575 -2.842 2.905 -2.842Q2.96 -2.842 3.021 -2.838Q3.082 -2.834 3.153 -2.816L3.116 -2.52Q3.068 -2.538 3.023 -2.546Q2.979 -2.553 2.927 -2.553Q2.834 -2.553 2.779 -2.525Q2.723 -2.498 2.692 -2.446Q2.661 -2.394 2.651 -2.322Q2.642 -2.25 2.642 -2.157L2.642 -1.754L3.038 -1.754L3.038 -1.465L2.638 -1.465L2.638 0L2.305 0ZM3.66 -0.755Q3.66 -0.64 3.71 -0.546Q3.76 -0.451 3.841 -0.385Q3.922 -0.318 4.03 -0.281Q4.137 -0.244 4.252 -0.244Q4.407 -0.244 4.522 -0.316Q4.637 -0.389 4.733 -0.507L4.984 -0.315Q4.707 0.044 4.207 0.044Q4 0.044 3.832 -0.026Q3.663 -0.096 3.547 -0.22Q3.43 -0.344 3.367 -0.512Q3.304 -0.681 3.304 -0.877Q3.304 -1.073 3.373 -1.241Q3.441 -1.41 3.562 -1.534Q3.682 -1.658 3.848 -1.728Q4.015 -1.798 4.211 -1.798Q4.444 -1.798 4.605 -1.717Q4.766 -1.636 4.87 -1.504Q4.973 -1.373 5.019 -1.208Q5.066 -1.043 5.066 -0.873L5.066 -0.755ZM4.711 -1.021Q4.707 -1.132 4.675 -1.225Q4.644 -1.317 4.581 -1.386Q4.518 -1.454 4.424 -1.493Q4.329 -1.532 4.204 -1.532Q4.081 -1.532 3.98 -1.486Q3.878 -1.439 3.808 -1.365Q3.737 -1.291 3.698 -1.201Q3.66 -1.11 3.66 -1.021Z';

const DOT_RADIUS_U = 0.366;
const DOT_LABYRINTH_POS: Point = [-1.634, -1.411];
const DOT_LIFE_POS: Point = [6.503, -1.411];

// fns

const inverseRotatePoint = ([x, y]: Point, rotDeg: number): Point => {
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
  pt: Point,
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
  p1: Point,
  p2: Point,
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

/**
 * Returns the two maze chips missing from a card back's 6-chip loop, sorted by chip id ascending:
 * `[lowerIdChip, higherIdChip]` -> `[labyrinthDotChip, lifeDotChip]`.
 */
export const getMissingMazeChips = (
  allChips: readonly MazeChipSelect[],
  cardChipLoop: MazeChipLoop,
): readonly [MazeChipSelect, MazeChipSelect] => {
  const presentIds = new Set(cardChipLoop.map((c) => c.id));
  const missing = allChips
    .filter((chip) => !presentIds.has(chip.id))
    .toSorted((a, b) => a.id - b.id);

  if (missing.length !== 2) {
    throw new Error(
      `Expected exactly 2 missing maze chips (out of ${allChips.length}), found ${missing.length}`,
    );
  }

  return [missing[0]!, missing[1]!];
};

export const chipToMazeHex = (color: CardColorSelect): string =>
  chroma.oklch(0.75, color.oklch_c, color.oklch_h).hex();

/**
 * Renders the static outlined "labyrinth life" wordmark with per-card missing-chip dot fills,
 * scaled by `u = innerRadius / 24` and rotated by `rotDeg` (0°, 60° … 300°) about card centre.
 */
export const createMazeLogo = (
  opts: DrawCardOpts,
  allChips: readonly MazeChipSelect[],
  cardChipLoop: MazeChipLoop,
  cardColorById: Map<number, CardColorSelect>,
  rotDeg: number,
): G => {
  const u = opts.card.innerRadius / 24;
  const [chipLabyrinth, chipLife] = getMissingMazeChips(allChips, cardChipLoop);
  const dotLabyrinthHex = chipToMazeHex(cardColorById.get(chipLabyrinth.color_id)!);
  const dotLifeHex = chipToMazeHex(cardColorById.get(chipLife.color_id)!);

  const logoGroup = createGroup('maze-logo').attr(
    'transform',
    rotDeg === 0 ? `scale(${u})` : `rotate(${rotDeg}) scale(${u})`,
  );

  const wordmark = createGroup('wordmark');

  wordmark.add(
    new Path()
      .plot(WORDMARK_LABYRINTH_D)
      .attr('transform', 'translate(-10.44 1.094)')
      .fill(getFill('#000000')),
  );
  wordmark.add(
    new Circle()
      .id('dot-labyrinth')
      .radius(DOT_RADIUS_U)
      .center(...DOT_LABYRINTH_POS)
      .fill(getFill(dotLabyrinthHex)),
  );
  wordmark.add(
    new Path()
      .plot(WORDMARK_LIFE_D)
      .attr('transform', 'translate(5.097 1.094)')
      .fill(getFill('#000000')),
  );
  wordmark.add(
    new Circle()
      .id('dot-life')
      .radius(DOT_RADIUS_U)
      .center(...DOT_LIFE_POS)
      .fill(getFill(dotLifeHex)),
  );

  logoGroup.add(wordmark);
  return logoGroup;
};
