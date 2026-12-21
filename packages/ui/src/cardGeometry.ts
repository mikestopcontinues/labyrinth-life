export type TileType = 'wall' | 'fork' | 'loop' | 'west' | 'east';

export type CardPoint = readonly [number, number];

export const SQRT3 = Math.sqrt(3);
export const INV_SQRT3 = 1 / SQRT3;

/** Exact canonical print radii and geometry ratios (src/commands/draw/drawBaseCard.ts). */
export const CARD_DEFAULT_OUTER_RADIUS = 90_090;
export const CARD_DEFAULT_INNER_RADIUS = 84_084;
export const CARD_BORDER_RATIO = 2 / 30;
export const CARD_INNER_CORNER_RATIO = (0.01875 * 1.5) / 2;
export const CARD_CORRIDOR_STROKE_RATIO = 0.01875 * 1.25;
export const CARD_PATH_BUFFER = 1 + 0.0625 * 1.25;
export const CARD_HEX_SIZE_RATIO = 0.75;
export const CARD_HEX_BORDER_RATIO = 0.025;

/** Normalized viewport radii for interactive board & component rendering (`viewBox="-106 -94 212 188"`). */
export const CARD_OUTER_R = 100;
export const CARD_INNER_R = CARD_OUTER_R * (CARD_DEFAULT_INNER_RADIUS / CARD_DEFAULT_OUTER_RADIUS);
export const CARD_PATH_COLOR = '#b0b4b3';
export const CARD_N_CORRIDOR_COLOR = 'oklch(66% 0.005 180)';

const fmt = (n: number): string => String(Math.round(n * 10_000) / 10_000);
const degToRad = (deg: number): number => (deg * Math.PI) / 180;
const ptDist = (a: CardPoint, b: CardPoint): number => Math.hypot(b[0] - a[0], b[1] - a[1]);
const ptTravel = (a: CardPoint, b: CardPoint, ratio: number): CardPoint => [
  a[0] + (b[0] - a[0]) * ratio,
  a[1] + (b[1] - a[1]) * ratio,
];
const ptMean = (...pts: readonly CardPoint[]): CardPoint => [
  pts.reduce((sum, p) => sum + p[0], 0) / pts.length,
  pts.reduce((sum, p) => sum + p[1], 0) / pts.length,
];
const lineExtendBy = (a: CardPoint, b: CardPoint, d: number): CardPoint => {
  const dist = ptDist(a, b);
  return ptTravel(a, b, (dist + d) / dist);
};
const pythLeg = (leg: number, hyp: number): number => Math.sqrt(Math.max(0, hyp * hyp - leg * leg));
const isOriginPt = (pt: CardPoint, eps: number): boolean =>
  Math.abs(pt[0]) <= eps && Math.abs(pt[1]) <= eps;

export const getCardHexPoints = (radius: number, pointyTop = false): readonly CardPoint[] => {
  const startDeg = pointyTop ? -90 : 240;
  const out: CardPoint[] = [];
  for (let i = 0; i < 6; i++) {
    const rad = degToRad(startDeg + i * 60);
    out.push([radius * Math.cos(rad), radius * Math.sin(rad)]);
  }
  return out;
};

/**
 * Builds an exact analytical rounded-corner regular hexagon SVG path (`120°` circular-arc fillets).
 */
export const buildRoundedHexSvgPath = (
  radius: number,
  cornerRadius: number,
  pointyTop = false,
): string => {
  const pts = getCardHexPoints(radius, pointyTop);
  if (cornerRadius <= 1e-5) {
    return `M ${pts.map(([x, y]) => `${fmt(x)} ${fmt(y)}`).join(' L ')} Z`;
  }
  const maxFillet = (radius * SQRT3) / 2;
  const rEff = Math.min(cornerRadius, maxFillet);
  const setback = rEff * INV_SQRT3;
  const parts: string[] = [];
  for (let i = 0; i < 6; i++) {
    const prev = pts[(i + 5) % 6]!;
    const curr = pts[i]!;
    const next = pts[(i + 1) % 6]!;
    const pIn = ptTravel(curr, prev, setback / ptDist(curr, prev));
    const pOut = ptTravel(curr, next, setback / ptDist(curr, next));
    parts.push(`${i === 0 ? 'M' : 'L'} ${fmt(pIn[0])} ${fmt(pIn[1])}`);
    parts.push(`A ${fmt(rEff)} ${fmt(rEff)} 0 0 1 ${fmt(pOut[0])} ${fmt(pOut[1])}`);
  }
  parts.push('Z');
  return parts.join(' ');
};

/**
 * Offsets each polygon edge `i` (`pts[i] -> pts[i+1]`) inward by `edgeInsets[i]` and fillets each
 * resulting vertex `i` with an exact tangent circular arc of radius `vertexRadii[i]`.
 */
export const buildInsetRoundedPolygonSvgPath = (
  pts: readonly CardPoint[],
  edgeInsets: readonly number[],
  vertexRadii: readonly number[],
): string => {
  const m = pts.length;
  let signedArea2 = 0;
  for (let i = 0; i < m; i++) {
    const a = pts[i]!;
    const b = pts[(i + 1) % m]!;
    signedArea2 += a[0] * b[1] - b[0] * a[1];
  }
  const orient = signedArea2 >= 0 ? 1 : -1;

  const lineOrigins: CardPoint[] = [];
  const lineDirs: CardPoint[] = [];
  for (let i = 0; i < m; i++) {
    const a = pts[i]!;
    const b = pts[(i + 1) % m]!;
    const dx = b[0] - a[0];
    const dy = b[1] - a[1];
    const len = Math.hypot(dx, dy) || 1;
    const ex = dx / len;
    const ey = dy / len;
    const nx = orient * -ey;
    const ny = orient * ex;
    const inset = edgeInsets[i] ?? 0;
    lineOrigins.push([a[0] + inset * nx, a[1] + inset * ny]);
    lineDirs.push([ex, ey]);
  }

  const insetVerts: CardPoint[] = [];
  for (let i = 0; i < m; i++) {
    const prevIdx = (i + m - 1) % m;
    const q1 = lineOrigins[prevIdx]!;
    const d1 = lineDirs[prevIdx]!;
    const q2 = lineOrigins[i]!;
    const d2 = lineDirs[i]!;
    const cross = d1[0] * d2[1] - d1[1] * d2[0];
    if (Math.abs(cross) < 1e-7) {
      insetVerts.push(q2);
    } else {
      const rx = q2[0] - q1[0];
      const ry = q2[1] - q1[1];
      const t = (rx * d2[1] - ry * d2[0]) / cross;
      insetVerts.push([q1[0] + t * d1[0], q1[1] + t * d1[1]]);
    }
  }

  const parts: string[] = [];
  const lenEps = Math.max(1e-5, ptDist(insetVerts[0]!, insetVerts[1]!) * 1e-4);

  for (let i = 0; i < m; i++) {
    const prev = insetVerts[(i + m - 1) % m]!;
    const curr = insetVerts[i]!;
    const next = insetVerts[(i + 1) % m]!;
    const rReq = vertexRadii[i] ?? 0;

    const inDx = curr[0] - prev[0];
    const inDy = curr[1] - prev[1];
    const inLen = Math.hypot(inDx, inDy);
    const outDx = next[0] - curr[0];
    const outDy = next[1] - curr[1];
    const outLen = Math.hypot(outDx, outDy);

    if (rReq <= 0 || inLen < lenEps || outLen < lenEps) {
      parts.push(`${i === 0 ? 'M' : 'L'} ${fmt(curr[0])} ${fmt(curr[1])}`);
      continue;
    }

    const uxIn = inDx / inLen;
    const uyIn = inDy / inLen;
    const uxOut = outDx / outLen;
    const uyOut = outDy / outLen;
    const cosInterior = Math.max(-0.999, Math.min(0.999, -(uxIn * uxOut + uyIn * uyOut)));
    const halfTheta = 0.5 * Math.acos(cosInterior);
    const tanHalf = Math.tan(halfTheta);

    if (tanHalf < 1e-3) {
      parts.push(`${i === 0 ? 'M' : 'L'} ${fmt(curr[0])} ${fmt(curr[1])}`);
      continue;
    }

    const maxSetback = 0.42 * Math.min(inLen, outLen);
    const setback = Math.min(rReq / tanHalf, maxSetback);
    const rEff = setback * tanHalf;
    const pEnter: CardPoint = [curr[0] - setback * uxIn, curr[1] - setback * uyIn];
    const pExit: CardPoint = [curr[0] + setback * uxOut, curr[1] + setback * uyOut];
    const turnCross = uxIn * uyOut - uyIn * uxOut;
    const sweepFlag: 0 | 1 = turnCross >= 0 ? 1 : 0;

    parts.push(`${i === 0 ? 'M' : 'L'} ${fmt(pEnter[0])} ${fmt(pEnter[1])}`);
    parts.push(
      `A ${fmt(rEff)} ${fmt(rEff)} 0 0 ${String(sweepFlag)} ${fmt(pExit[0])} ${fmt(pExit[1])}`,
    );
  }

  parts.push('Z');
  return parts.join(' ');
};

const sampleQuadBezier = (
  p0: CardPoint,
  ctrl: CardPoint,
  p2: CardPoint,
  tStart: number,
  tEnd: number,
  steps: number,
): CardPoint[] => {
  const out: CardPoint[] = [];
  for (let s = 0; s <= steps; s++) {
    const t = tStart + ((tEnd - tStart) * s) / steps;
    const mt = 1 - t;
    out.push([
      mt * mt * p0[0] + 2 * mt * t * ctrl[0] + t * t * p2[0],
      mt * mt * p0[1] + 2 * mt * t * ctrl[1] + t * t * p2[1],
    ]);
  }
  return out;
};

/**
 * Builds the concave `90°` spandrel gusset paths where a Power Pentagon's left and right borders
 * T-junction perpendicularly into the outer black card rim.
 */
export const buildPowerShoulderGussetPaths = (
  hexRadius: number,
  borderWidth: number,
  innerRadius: number,
  microRoundScale: number,
  includeOuterRimGusset = true,
): readonly string[] => {
  if (microRoundScale <= 0) return [];

  const rShoulder = borderWidth * 0.78 * microRoundScale;
  const s32 = SQRT3 / 2;
  const rimShiftIn = innerRadius * (28 / CARD_DEFAULT_INNER_RADIUS);
  const tuckOverlap = borderWidth * (12 / 910.2358);
  const halfB = borderWidth * 0.5;
  const paths: string[] = [];

  const makeConcaveGusset = (
    cx: number,
    cy: number,
    u1x: number,
    u1y: number,
    u2x: number,
    u2y: number,
  ): string => {
    const ax = cx + rShoulder * u1x;
    const ay = cy + rShoulder * u1y;
    const bx = cx + rShoulder * u2x;
    const by = cy + rShoulder * u2y;
    const sweep: 0 | 1 = u1x * u2y - u1y * u2x < 0 ? 1 : 0;
    const ox = cx - tuckOverlap * (u1x + u2x);
    const oy = cy - tuckOverlap * (u1y + u2y);
    return `M ${fmt(ox)} ${fmt(oy)} L ${fmt(ax)} ${fmt(ay)} A ${fmt(rShoulder)} ${fmt(rShoulder)} 0 0 ${String(sweep)} ${fmt(bx)} ${fmt(by)} Z`;
  };

  for (const side of [-1, 1] as const) {
    const nInX = -side * 0.5;
    const nInY = -s32;
    const tApexX = -side * s32;
    const tApexY = 0.5;
    const px = side * 0.75 * hexRadius + rimShiftIn * nInX;
    const py = -0.4330127 * hexRadius + rimShiftIn * nInY;

    paths.push(
      makeConcaveGusset(px + halfB * tApexX, py + halfB * tApexY, tApexX, tApexY, nInX, nInY),
    );
    if (includeOuterRimGusset) {
      paths.push(
        makeConcaveGusset(px - halfB * tApexX, py - halfB * tApexY, -tApexX, -tApexY, nInX, nInY),
      );
    }
  }

  return paths;
};

/**
 * Builds the standalone 5-vertex `Card_N` pentagon badge path.
 */
export const buildStandalonePowerPentagonSvgPath = (
  hexRadius: number,
  topCornerRadius: number,
  bottomTipCornerRadius: number,
  shoulderCornerRadius: number,
): string => {
  const pts = getCardHexPoints(hexRadius, false);
  const v0 = pts[0]!;
  const v1 = pts[1]!;
  const v2 = pts[2]!;
  const v5 = pts[5]!;
  const sLeft = ptMean(v0, v5);
  const sRight = ptMean(v1, v2);
  const tip: CardPoint = [0, 0];
  return buildInsetRoundedPolygonSvgPath(
    [v0, v1, sRight, tip, sLeft],
    [0, 0, 0, 0, 0],
    [
      topCornerRadius,
      topCornerRadius,
      shoulderCornerRadius,
      bottomTipCornerRadius,
      shoulderCornerRadius,
    ],
  );
};

export type CardCorridorSvgData = {
  /** Corridor fill paths grouped by local card sector `0..5` (`nn, ne, se, ss, sw, nw`). */
  readonly sectorPaths: readonly (readonly string[])[];
  /** Flattened corridor fill paths across all 6 sectors. */
  readonly paths: readonly string[];
  /** Per-tile internal divider lines (populated only when `microRoundScale <= 0`). */
  readonly sectorDividerLines: readonly (readonly [CardPoint, CardPoint][])[];
  /** 6 radial spoke lines from `(0, 0)` to inner hex vertices (used only when `microRoundScale <= 0`). */
  readonly spokeLines: readonly [CardPoint, CardPoint][];
  /** Combined `sectorDividerLines + spokeLines` (empty when `microRoundScale > 0`, as gaps are inset-baked). */
  readonly allWhiteLines: readonly [CardPoint, CardPoint][];
};

/**
 * Computes exact scale-independent `Card_N` corridor polygons across all 6 sectors (`wall`, `fork`,
 * `loop`, `west`, `east`), supporting both minimal micro-rounded (`microRoundScale = 1`) and sharp
 * mitered (`microRoundScale = 0`) tile geometry.
 */
export const buildCardCorridorSvgData = (
  tiles: readonly TileType[],
  innerRadius: number,
  microRoundScale = 1,
): CardCorridorSvgData => {
  const origin: CardPoint = [0, 0];
  const originEps = innerRadius * 1e-5;
  const points = getCardHexPoints(innerRadius, false);
  const dividerWidth = innerRadius * CARD_CORRIDOR_STROKE_RATIO;
  const hexToPoint = innerRadius * INV_SQRT3 * 0.75;
  const hexToEdge = hexToPoint * (SQRT3 / 2);

  const getWidthPts = (p1: CardPoint, p2: CardPoint): readonly [CardPoint, CardPoint] => {
    const triEdge = ptDist(p1, p2);
    return [
      ptTravel(p1, p2, (hexToEdge * CARD_PATH_BUFFER) / triEdge),
      ptTravel(p2, p1, (hexToEdge * CARD_PATH_BUFFER) / triEdge),
    ];
  };

  const sectorPaths: string[][] = [];
  const flatPaths: string[] = [];
  const sectorDividerLines: [CardPoint, CardPoint][][] = [];

  if (microRoundScale > 0) {
    const halfGap = dividerWidth * 0.5;
    const rTile = innerRadius * 0.0074 * microRoundScale;
    const rimBleed = 0;
    const steps = 18;

    for (let edgeIdx = 0; edgeIdx < 6; edgeIdx++) {
      const tileName = tiles[edgeIdx]!;
      const curPaths: string[] = [];
      sectorPaths.push(curPaths);
      sectorDividerLines.push([]);
      if (tileName === 'wall') continue;

      const point = points[edgeIdx]!;
      const nextPoint = points[(edgeIdx + 1) % 6]!;
      const triangle: readonly [CardPoint, CardPoint, CardPoint] = [origin, point, nextPoint];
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
          const widthPoints = getWidthPts(p1, p2);
          const c2 = ptTravel(p2, rightP2, (hexToPoint * CARD_PATH_BUFFER) / triLeg);
          const c1 = ptTravel(p1, rightP1, (hexToPoint * CARD_PATH_BUFFER) / triLeg);
          const isSpokeEdge = isOriginPt(p1, originEps) || isOriginPt(p2, originEps);

          const polyPts: CardPoint[] = [widthPoints[0], widthPoints[1], c2, middle, c1];
          const edgeInsets = [isSpokeEdge ? halfGap : rimBleed, 0, halfGap, halfGap, 0];
          const vertRadii = [
            isSpokeEdge ? rTile : 0,
            isSpokeEdge ? rTile : 0,
            rTile,
            rTile * 1.15,
            rTile,
          ];
          const d = buildInsetRoundedPolygonSvgPath(polyPts, edgeInsets, vertRadii);
          curPaths.push(d);
          flatPaths.push(d);
        }
        continue;
      }

      const variantIdx = tileName === 'loop' ? 0 : tileName === 'west' ? 1 : 2;
      const p = triangle[variantIdx % 3]!;
      const pr = triangle[(variantIdx + 1) % 3]!;
      const pl = triangle[(variantIdx + 2) % 3]!;
      const widthPointsR = getWidthPts(p, pr);
      const widthPointsL = getWidthPts(p, pl);

      const edgePoint = lineExtendBy(p, middle, triMidLeg);
      const distance = ptDist(p, widthPointsR[1]) / Math.sin(degToRad(60));
      const rightP1 = lineExtendBy(pl, middle, triMidLeg);
      const rightP2 = lineExtendBy(pr, middle, triMidLeg);

      const outerR = ptTravel(pr, rightP2, (hexToPoint * CARD_PATH_BUFFER) / triLeg);
      const ctrlOuter = ptTravel(p, edgePoint, distance / triLeg);
      const outerL = ptTravel(pl, rightP1, (hexToPoint * CARD_PATH_BUFFER) / triLeg);
      const innerApex = ptTravel(p, edgePoint, (hexToPoint * CARD_PATH_BUFFER) / triLeg);

      const isSpokeR = isOriginPt(p, originEps) || isOriginPt(pr, originEps);
      const isSpokeL = isOriginPt(p, originEps) || isOriginPt(pl, originEps);

      const arcR = sampleQuadBezier(outerR, ctrlOuter, outerL, 0, 0.5, steps);
      const ptsR: CardPoint[] = [widthPointsR[0], widthPointsR[1], ...arcR, innerApex];
      const insetsR = Array.from({ length: ptsR.length }, () => 0);
      const radiiR = Array.from({ length: ptsR.length }, () => 0);
      insetsR[0] = isSpokeR ? halfGap : rimBleed;
      insetsR[ptsR.length - 2] = halfGap;
      radiiR[0] = isSpokeR ? rTile : 0;
      radiiR[1] = isSpokeR ? rTile : 0;
      radiiR[2] = rTile * 0.6;
      radiiR[ptsR.length - 2] = rTile;
      radiiR[ptsR.length - 1] = rTile;
      const dR = buildInsetRoundedPolygonSvgPath(ptsR, insetsR, radiiR);
      curPaths.push(dR);
      flatPaths.push(dR);

      const arcL = sampleQuadBezier(outerR, ctrlOuter, outerL, 0.5, 1, steps);
      const ptsL: CardPoint[] = [innerApex, ...arcL, widthPointsL[1], widthPointsL[0]];
      const insetsL = Array.from({ length: ptsL.length }, () => 0);
      const radiiL = Array.from({ length: ptsL.length }, () => 0);
      insetsL[0] = halfGap;
      insetsL[ptsL.length - 2] = isSpokeL ? halfGap : rimBleed;
      radiiL[0] = rTile;
      radiiL[1] = rTile;
      radiiL[ptsL.length - 3] = rTile * 0.6;
      radiiL[ptsL.length - 2] = isSpokeL ? rTile : 0;
      radiiL[ptsL.length - 1] = isSpokeL ? rTile : 0;
      const dL = buildInsetRoundedPolygonSvgPath(ptsL, insetsL, radiiL);
      curPaths.push(dL);
      flatPaths.push(dL);
    }

    return {
      sectorPaths,
      paths: flatPaths,
      sectorDividerLines,
      spokeLines: [],
      allWhiteLines: [],
    };
  }

  const allWhiteLines: [CardPoint, CardPoint][] = [];
  for (let edgeIdx = 0; edgeIdx < 6; edgeIdx++) {
    const tileName = tiles[edgeIdx]!;
    const curPaths: string[] = [];
    const curLines: [CardPoint, CardPoint][] = [];
    sectorPaths.push(curPaths);
    sectorDividerLines.push(curLines);
    if (tileName === 'wall') continue;

    const point = points[edgeIdx]!;
    const nextPoint = points[(edgeIdx + 1) % 6]!;
    const triangle: readonly [CardPoint, CardPoint, CardPoint] = [origin, point, nextPoint];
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
        const d = `M ${fmt(wp[0][0])} ${fmt(wp[0][1])} L ${fmt(wp[1][0])} ${fmt(wp[1][1])} L ${fmt(c1[0])} ${fmt(c1[1])} L ${fmt(middle[0])} ${fmt(middle[1])} L ${fmt(c2[0])} ${fmt(c2[1])} Z`;
        curPaths.push(d);
        flatPaths.push(d);
      }
      for (const p of triangle) {
        curLines.push([p, middle]);
        allWhiteLines.push([p, middle]);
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
    const d = `M ${fmt(wpR[0][0])} ${fmt(wpR[0][1])} L ${fmt(wpR[1][0])} ${fmt(wpR[1][1])} L ${fmt(cR[0])} ${fmt(cR[1])} Q ${fmt(qCtrl[0])} ${fmt(qCtrl[1])} ${fmt(cL[0])} ${fmt(cL[1])} L ${fmt(wpL[1][0])} ${fmt(wpL[1][1])} L ${fmt(wpL[0][0])} ${fmt(wpL[0][1])} L ${fmt(innerCorner[0])} ${fmt(innerCorner[1])} Z`;
    curPaths.push(d);
    flatPaths.push(d);
    curLines.push([p, e]);
    allWhiteLines.push([p, e]);
  }

  const spokeLines: [CardPoint, CardPoint][] = points.map((pt) => [origin, pt]);
  allWhiteLines.push(...spokeLines);

  return {
    sectorPaths,
    paths: flatPaths,
    sectorDividerLines,
    spokeLines,
    allWhiteLines,
  };
};

const corridorCache = new Map<string, CardCorridorSvgData>();
const CORRIDOR_CACHE_LIMIT = 512;

export const getCachedCardCorridors = (
  tiles: readonly TileType[],
  innerRadius: number,
  microRoundScale = 1,
): CardCorridorSvgData => {
  const key = `${tiles.join(',')}|${Math.round(innerRadius * 100)}|${Math.round(microRoundScale * 1000)}`;
  const hit = corridorCache.get(key);
  if (hit) return hit;
  const computed = buildCardCorridorSvgData(tiles, innerRadius, microRoundScale);
  if (corridorCache.size >= CORRIDOR_CACHE_LIMIT) {
    const oldestKey = corridorCache.keys().next().value;
    if (oldestKey !== undefined) corridorCache.delete(oldestKey);
  }
  corridorCache.set(key, computed);
  return computed;
};

export type CardNLayoutOptions = {
  readonly outerRadius?: number;
  readonly innerRadius?: number;
  readonly borderRatio?: number;
  readonly innerCornerRatio?: number;
  readonly hexSizeRatio?: number;
  readonly hexBorderRatio?: number;
  readonly microRoundScale?: number;
};

export type CardNLayoutMetrics = {
  readonly outerRadius: number;
  readonly innerRadius: number;
  readonly microRoundScale: number;
  readonly innerCornerRadius: number;
  readonly trimCornerRadius: number;
  readonly frontStrokeCenterRadius: number;
  readonly frontStrokeWidth: number;
  readonly frontCornerRadius: number;
  readonly bleedStrokeWidth: number;
  readonly bleedCornerRadius: number;
  readonly dividerStrokeWidth: number;
  readonly roleHexRadius: number;
  readonly roleHexBorderWidth: number;
  readonly roleHexCornerRadius: number;
  readonly roleFontSize: number;
  readonly roleLineHeight: number;
  readonly roleBaselineShift: number;
  readonly powerTitleFontSize: number;
  readonly powerTitleBaselineY: number;
  readonly powerBlurbFontSize: number;
  readonly powerBlurbBaselineY: number;
  readonly powerGlyphCy: number;
  readonly powerGlyphScale: number;
  readonly cornerVertices: readonly CardPoint[];
  readonly innerMaskPath: string;
  readonly trimOuterPath: string;
  readonly frontBorderPath: string;
  readonly roleHexPath: string;
  readonly powerPentagonPath: string;
  readonly powerStandalonePentagonPath: string;
  readonly powerShoulderGussetPaths: readonly string[];
  readonly powerShoulderInsideGussetPaths: readonly string[];
};

/**
 * Computes all scale-independent `Card_N` polygon paths, corner radii, rim-shoulder gussets,
 * optically centered role text baselines, and power corner icon transforms from one source of truth.
 */
export const computeCardNLayoutMetrics = (options?: CardNLayoutOptions): CardNLayoutMetrics => {
  const innerRadius = options?.innerRadius ?? CARD_DEFAULT_INNER_RADIUS;
  const outerRadius = options?.outerRadius ?? (innerRadius * 30) / 28;
  const borderRatio = options?.borderRatio ?? CARD_BORDER_RATIO;
  const innerCornerRatio = options?.innerCornerRatio ?? CARD_INNER_CORNER_RATIO;
  const hexSizeRatio = options?.hexSizeRatio ?? CARD_HEX_SIZE_RATIO;
  const hexBorderRatio = options?.hexBorderRatio ?? CARD_HEX_BORDER_RATIO;
  const microRoundScale = options?.microRoundScale ?? 1;

  const innerCornerRadius = innerRadius * innerCornerRatio;
  const trimCornerRadius = innerCornerRadius + (outerRadius - innerRadius);
  const frontStrokeCenterRadius = (outerRadius * 29) / 30;
  const frontStrokeWidth = outerRadius * borderRatio * 0.875;
  const frontCornerRadius = innerCornerRadius + frontStrokeWidth / 2;
  const bleedStrokeWidth = outerRadius * borderRatio * 1.75;
  const bleedCornerRadius = innerCornerRadius + bleedStrokeWidth / 2;
  const dividerStrokeWidth = innerRadius * CARD_CORRIDOR_STROKE_RATIO;

  const roleHexRadius = innerRadius * INV_SQRT3 * hexSizeRatio;
  const roleHexBorderWidth = roleHexRadius * hexBorderRatio;
  const roleHexCornerRadius =
    microRoundScale > 0 ? roleHexBorderWidth * (0.85 * microRoundScale + 0.5) : 0;

  const roleFontSize = roleHexRadius * 0.21875;
  const roleLineHeight = roleFontSize * 1.125;
  const roleBaselineShift = roleFontSize * 0.2;

  const powerTitleFontSize = roleHexRadius * 0.21875 * 0.71875;
  const powerTitleBaselineY = -roleHexRadius * 0.635 + powerTitleFontSize * 0.35;
  const powerBlurbFontSize = roleHexRadius * 0.21875 * 0.75 * 0.875;
  const powerBlurbBaselineY = -roleHexRadius * 0.475 + powerBlurbFontSize * 0.22;
  const powerGlyphCy = -roleHexRadius * 0.235;
  const powerGlyphScale = roleHexRadius * 0.132;

  const cornerVertices = getCardHexPoints(innerRadius, false);
  const innerMaskPath = buildRoundedHexSvgPath(innerRadius, innerCornerRadius, false);
  const trimOuterPath = buildRoundedHexSvgPath(outerRadius, trimCornerRadius, false);
  const frontBorderPath = buildRoundedHexSvgPath(frontStrokeCenterRadius, frontCornerRadius, false);
  const roleHexPath = buildRoundedHexSvgPath(roleHexRadius, roleHexCornerRadius, true);
  const powerPentagonPath = buildRoundedHexSvgPath(roleHexRadius, roleHexCornerRadius, false);
  const shoulderCornerR = microRoundScale > 0 ? roleHexBorderWidth * 0.78 * microRoundScale : 0;
  const powerStandalonePentagonPath = buildStandalonePowerPentagonSvgPath(
    roleHexRadius,
    roleHexCornerRadius,
    innerCornerRadius,
    shoulderCornerR,
  );
  const powerShoulderGussetPaths = buildPowerShoulderGussetPaths(
    roleHexRadius,
    roleHexBorderWidth,
    innerRadius,
    microRoundScale,
    true,
  );
  const powerShoulderInsideGussetPaths = buildPowerShoulderGussetPaths(
    roleHexRadius,
    roleHexBorderWidth,
    innerRadius,
    microRoundScale,
    false,
  );

  return {
    outerRadius,
    innerRadius,
    microRoundScale,
    innerCornerRadius,
    trimCornerRadius,
    frontStrokeCenterRadius,
    frontStrokeWidth,
    frontCornerRadius,
    bleedStrokeWidth,
    bleedCornerRadius,
    dividerStrokeWidth,
    roleHexRadius,
    roleHexBorderWidth,
    roleHexCornerRadius,
    roleFontSize,
    roleLineHeight,
    roleBaselineShift,
    powerTitleFontSize,
    powerTitleBaselineY,
    powerBlurbFontSize,
    powerBlurbBaselineY,
    powerGlyphCy,
    powerGlyphScale,
    cornerVertices,
    innerMaskPath,
    trimOuterPath,
    frontBorderPath,
    roleHexPath,
    powerPentagonPath,
    powerStandalonePentagonPath,
    powerShoulderGussetPaths,
    powerShoulderInsideGussetPaths,
  };
};

/** Precomputed canonical `Card_N` metrics at standard interactive `outerRadius = 100`. */
export const STANDARD_CARD_LAYOUT: CardNLayoutMetrics = computeCardNLayoutMetrics({
  outerRadius: CARD_OUTER_R,
  innerRadius: CARD_INNER_R,
  microRoundScale: 1,
});

export const INNER_HEX_PATH = STANDARD_CARD_LAYOUT.innerMaskPath;
export const OUTER_HEX_PATH = STANDARD_CARD_LAYOUT.trimOuterPath;
