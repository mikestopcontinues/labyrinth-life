import type { CardDef, EdgeIdx, Portal } from '@labyrinth-life/engine';

export type Point = readonly [number, number];

export const SQRT3 = Math.sqrt(3);
export const INV_SQRT3 = 1 / SQRT3;

/** Matches committed src/commands/draw/drawBaseCard.ts + drawGameCard.ts geometry! */
export const CARD_OUTER_R = 100;
export const CARD_INNER_R = CARD_OUTER_R * (84_084 / 90_090);
export const CARD_BORDER_THICKNESS = ((CARD_OUTER_R - CARD_INNER_R) * SQRT3) / 2;
export const CARD_INNER_CORNER_R = CARD_INNER_R * ((0.01875 * 1.5) / 2);
export const CARD_OUTER_CORNER_R = CARD_INNER_CORNER_R + CARD_BORDER_THICKNESS;
export const CARD_STROKE_RATIO = 0.01875 * 1.25;
export const CARD_PATH_BUFFER = 1 + 0.0625 * 1.25;
export const CARD_PATH_COLOR = '#b0b4b3';

const degToRad = (d: number): number => (d * Math.PI) / 180;
const ptDist = (a: Point, b: Point): number => Math.hypot(b[0] - a[0], b[1] - a[1]);
const ptTravel = (a: Point, b: Point, r: number): Point => [
  a[0] + (b[0] - a[0]) * r,
  a[1] + (b[1] - a[1]) * r,
];
const ptMean = (...pts: Point[]): Point => [
  pts.reduce((s, p) => s + p[0], 0) / pts.length,
  pts.reduce((s, p) => s + p[1], 0) / pts.length,
];
const lineExtendBy = (a: Point, b: Point, d: number): Point => {
  const dist = ptDist(a, b);
  return ptTravel(a, b, (dist + d) / dist);
};
const pythLeg = (a: number, c: number): number => Math.sqrt(c * c - a * a);

export const getHexPoints = (r: number, pointyTop = false): Point[] => {
  const start = pointyTop ? -90 : 240;
  const pts: Point[] = [];
  for (let i = 0; i < 6; i++) {
    const ang = degToRad(start + i * 60);
    pts.push([r * Math.cos(ang), r * Math.sin(ang)]);
  }
  return pts;
};

export const roundedHexPath = (r: number, filletR: number, pointyTop = false): string => {
  const pts = getHexPoints(r, pointyTop);
  if (filletR <= 0.001) {
    return `M ${pts.map(([x, y]) => `${x.toFixed(2)} ${y.toFixed(2)}`).join(' L ')} Z`;
  }
  const maxFillet = (r * SQRT3) / 2;
  const rad = Math.min(filletR, maxFillet);
  const setback = rad * INV_SQRT3;
  const parts: string[] = [];
  for (let i = 0; i < 6; i++) {
    const prev = pts[(i + 5) % 6]!;
    const curr = pts[i]!;
    const next = pts[(i + 1) % 6]!;
    const pIn = ptTravel(curr, prev, setback / ptDist(curr, prev));
    const pOut = ptTravel(curr, next, setback / ptDist(curr, next));
    parts.push(`${i === 0 ? 'M' : 'L'} ${pIn[0].toFixed(2)} ${pIn[1].toFixed(2)}`);
    parts.push(
      `A ${rad.toFixed(2)} ${rad.toFixed(2)} 0 0 1 ${pOut[0].toFixed(2)} ${pOut[1].toFixed(2)}`,
    );
  }
  parts.push('Z');
  return parts.join(' ');
};

export type CardTileSvgData = {
  readonly paths: readonly string[];
  readonly whiteLines: readonly [Point, Point][];
};

const cardGeometryCache = new Map<string, CardTileSvgData>();

export const buildCardTileSvgData = (card: CardDef): CardTileSvgData => {
  const cacheKey = card.tiles.join(',');
  const cached = cardGeometryCache.get(cacheKey);
  if (cached) return cached;

  const radius = CARD_INNER_R;
  const origin: Point = [0, 0];
  const points = getHexPoints(radius, false);
  const hexToPoint = radius * INV_SQRT3 * 0.75;
  const hexToEdge = hexToPoint * (SQRT3 / 2);

  const getWidthPts = (p1: Point, p2: Point): readonly [Point, Point] => {
    const triEdge = ptDist(p1, p2);
    return [
      ptTravel(p1, p2, (hexToEdge * CARD_PATH_BUFFER) / triEdge),
      ptTravel(p2, p1, (hexToEdge * CARD_PATH_BUFFER) / triEdge),
    ];
  };

  const paths: string[] = [];
  const whiteLines: [Point, Point][] = [];

  for (let edgeIdx = 0; edgeIdx < 6; edgeIdx++) {
    const tileName = card.tiles[edgeIdx]!;
    if (tileName === 'wall') continue;

    const point = points[edgeIdx]!;
    const nextPoint = points[(edgeIdx + 1) % 6]!;
    const triangle: readonly [Point, Point, Point] = [origin, point, nextPoint];
    const middle = ptMean(...triangle);
    const triEdge = ptDist(origin, point);
    const triHalf = triEdge / 2;
    const triLeg = pythLeg(triHalf, triEdge);
    const triMidLeg = pythLeg(triHalf, ptDist(origin, middle));

    if (tileName === 'fork') {
      for (const [p1, p2] of [
        [origin, point],
        [point, nextPoint],
        [nextPoint, origin],
      ] as const) {
        const rightP1 = lineExtendBy(p1, middle, triMidLeg);
        const rightP2 = lineExtendBy(p2, middle, triMidLeg);
        const wp = getWidthPts(p1, p2);
        const c1 = ptTravel(p2, rightP2, (hexToPoint * CARD_PATH_BUFFER) / triLeg);
        const c2 = ptTravel(p1, rightP1, (hexToPoint * CARD_PATH_BUFFER) / triLeg);
        paths.push(
          `M ${wp[0][0].toFixed(2)} ${wp[0][1].toFixed(2)} L ${wp[1][0].toFixed(2)} ${wp[1][1].toFixed(2)} L ${c1[0].toFixed(2)} ${c1[1].toFixed(2)} L ${middle[0].toFixed(2)} ${middle[1].toFixed(2)} L ${c2[0].toFixed(2)} ${c2[1].toFixed(2)} Z`,
        );
      }
      for (const p of triangle) {
        whiteLines.push([p, middle]);
      }
      continue;
    }

    const variantIdx = tileName === 'loop' ? 0 : tileName === 'west' ? 1 : 2;
    const p = triangle[variantIdx % 3]!;
    const pr = triangle[(variantIdx + 1) % 3]!;
    const pl = triangle[(variantIdx + 2) % 3]!;
    const e = ptMean(pr, pl);
    const wpR = getWidthPts(p, pr);
    const wpL = getWidthPts(p, pl);
    const edgePoint = lineExtendBy(p, middle, triMidLeg);
    const distance = ptDist(p, wpR[1]) / Math.sin(degToRad(60));
    const rightP1 = lineExtendBy(pl, middle, triMidLeg);
    const rightP2 = lineExtendBy(pr, middle, triMidLeg);

    const cR = ptTravel(pr, rightP2, (hexToPoint * CARD_PATH_BUFFER) / triLeg);
    const qCtrl = ptTravel(p, edgePoint, distance / triLeg);
    const cL = ptTravel(pl, rightP1, (hexToPoint * CARD_PATH_BUFFER) / triLeg);
    const innerCorner = ptTravel(p, edgePoint, (hexToPoint * CARD_PATH_BUFFER) / triLeg);

    paths.push(
      `M ${wpR[0][0].toFixed(2)} ${wpR[0][1].toFixed(2)} L ${wpR[1][0].toFixed(2)} ${wpR[1][1].toFixed(2)} L ${cR[0].toFixed(2)} ${cR[1].toFixed(2)} Q ${qCtrl[0].toFixed(2)} ${qCtrl[1].toFixed(2)} ${cL[0].toFixed(2)} ${cL[1].toFixed(2)} L ${wpL[1][0].toFixed(2)} ${wpL[1][1].toFixed(2)} L ${wpL[0][0].toFixed(2)} ${wpL[0][1].toFixed(2)} L ${innerCorner[0].toFixed(2)} ${innerCorner[1].toFixed(2)} Z`,
    );
    whiteLines.push([p, e]);
  }

  for (const pt of points) {
    whiteLines.push([origin, pt]);
  }

  const data: CardTileSvgData = { paths, whiteLines };
  cardGeometryCache.set(cacheKey, data);
  return data;
};

export const INNER_HEX_PATH = roundedHexPath(CARD_INNER_R, CARD_INNER_CORNER_R, false);
export const OUTER_HEX_PATH = roundedHexPath(CARD_OUTER_R, CARD_OUTER_CORNER_R, false);
export const HEX_CORNER_POINTS = getHexPoints(CARD_INNER_R, false);
export const ROLE_HEX_RADIUS = CARD_INNER_R * INV_SQRT3 * 0.75;
export const ROLE_HEX_BORDER = ROLE_HEX_RADIUS * 0.025;
export const ROLE_HEX_POINTS_STR = getHexPoints(ROLE_HEX_RADIUS, true)
  .map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`)
  .join(' ');
export const POWER_HEX_POINTS_STR = getHexPoints(ROLE_HEX_RADIUS, false)
  .map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`)
  .join(' ');

export const getPortalLocalPoint = (localEdge: EdgeIdx, portal: Portal): Point => {
  const sectorDeg = -90 + localEdge * 60;
  let posDeg = sectorDeg;
  let dist = CARD_INNER_R * 0.72;
  if (portal === 'ccw') {
    posDeg = sectorDeg - 19;
    dist = CARD_INNER_R * 0.56;
  } else if (portal === 'cw') {
    posDeg = sectorDeg + 19;
    dist = CARD_INNER_R * 0.56;
  }
  const rad = degToRad(posDeg);
  return [Math.cos(rad) * dist, Math.sin(rad) * dist];
};
